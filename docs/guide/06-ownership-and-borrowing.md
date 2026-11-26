# 6. Ownership and borrowing

Kl manages memory by hand: `alloc` and `free`, with `defer` to make sure the
`free` happens, and no garbage collector. The compiler checks the rules that
make that safe, when it compiles the program, with nothing to write but the
types:

- every piece of heap memory has one **owner** (a `box`, a `[dyn]` array,
  a String), and ownership **moves**: from a variable to another, into a
  function, out of it;
- everything else that points at memory is a **view** (a pointer, a slice,
  a `str`), which *borrows* it: a view can't outlive what it views, and
  nothing may grow, free or write what it views while the view is in use.

So a program can't use memory after freeing it, free it twice, keep a
pointer into a function that has returned, or keep a slice of an array that
grew and moved its elements. What is left to run time: leaks (the leak
checker), null pointers and indexes out of range (every build), and code
written in `unsafe` blocks with raw pointers, for what the rules can't
express (a checked build).

The chapter starts with pointers, the heap and the growable types, then
the rules.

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
- A pointer is a *view* of memory something else holds, so it can be a
  parameter or a local variable, but not a struct's field: "Views", below.

### Read-only pointers

`*const T` is a pointer that can only read, the pointer form of chapter 5's
`[]const T`. `&` of a `let` gives one; a `*T` becomes a `*const T` wherever
one is expected (an argument, a result, an assignment, `==`), but never the
other way round.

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
    for x in squares { total += x; }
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
result) are read-only too. A `[dyn]` array is an *owner* of its elements:
copying it moves it (below), so there is never a second handle to the same
elements. The element type can be anything but a view: structs, boxes,
Strings, other `[dyn]` arrays. `==` compares the elements (with an array or
slice too), not the handles: two `[dyn]` arrays with equal elements are
equal wherever their elements live.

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

## Owners move

The **owners** are `box T`, `box []T`, `[dyn]T` and `String`, and so is any
struct, enum or array that holds one. `let`, assignment, passing one to a
function, returning it, and putting it in a struct or an array **move** it:
the place it came from is empty until it gets a new value. Types without
owners (numbers, plain structs and arrays, views) are copied, as before.

```kl flags="--leak-check"
fn total(xs: [dyn]i64) -> i64 {          // takes the array, so frees it
    var t = 0;
    for x in xs { t += x; }
    free(xs);
    t
}

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    let ys = xs;                         // xs moves into ys
    print(total(ys), "\n");              // and ys into total
    xs = [];                             // xs can have a new value
    append(&xs, 4);
    print(xs[0], "\n");
    free(xs);
}
```
```text output
6
4
```
```text stderr
0 allocations outstanding
```

Using an owner after it moved is an error, with a note at the move:

```kl fail
fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    let ys = xs;
    print(xs.len, "\n");
    free(ys);
}
```
```text error
error: `xs` is used here after it was moved
note: `xs` is moved here
```

`free` moves too, so a second `free` is an error, and so is one that might
happen twice: the compiler follows every way through `if`, `match`, loops,
`break` and `return`.

```kl fail
fn main() {
    var buf = alloc([]u8, 16);
    if buf.len > 8 { free(buf); }
    free(buf);
}
```
```text error
error: `buf` is freed here, but it may have been freed
```

Moves are followed into fields, and into what a box holds: `let next =
p.next;` moves the rest of a list out of the node `p` owns, and `free(p)`
then frees the node alone (it is shallow: what was moved out of it is
fine). That is the loop in the linked list above.

A `defer` that uses a value uses it when its block ends, so moving the value
before that is an error:

```kl fail
fn consume(xs: [dyn]i64) { free(xs); }

fn main() {
    var xs: [dyn]i64 = [];
    defer free(xs);
    consume(xs);
}
```
```text error
error: cannot move `xs` here: a deferred statement uses it when the block ends
```

## take, swap and clone

An owner can't move out of an element of an array, out of what a view
points to, or out of a top-level variable: that would leave a hole the
compiler can't follow. Three built-ins do what is needed instead:

- `take(&place)` moves the value out and leaves the empty value in its
  place (`null`, `[]`, an empty String, zero);
- `swap(&a, &b)` exchanges two values;
- `clone(x)` makes a deep copy: every owner in `x` is copied too.

```kl flags="--leak-check"
struct Slot { name: String, data: box []u8 }

fn main() {
    var slots: [dyn]Slot = [];
    var n: String = [];
    append(&n, "first");
    append(&slots, Slot { name: n, data: alloc([]u8, 4) });
    let s = take(&slots[0]);             // slots[0] is empty now
    print(s.name, " ", slots[0].name.len, "\n");
    var a = clone(s.name);               // a copy of the text
    var b: String = [];
    append(&b, "second");
    swap(&a, &b);
    print(a, " ", b, "\n");
    free(a);
    free(b);
    free(s.name);
    free(s.data);
    free(slots);
}
```
```text output
first 0
second first
```
```text stderr
0 allocations outstanding
```

```kl fail
fn main() {
    var names: [dyn]String = [];
    append(&names, []);
    let first = names[0];
}
```
```text error
error: cannot move this String out of an element of an array
```

## drop: freeing everything an owner owns

`free` is shallow: `free(s)` frees the one block `s` owns, and what the
block points to stays (the loop in the linked list above frees each node
for that reason). `drop(x)` is its deep form: it takes any value by move
and frees everything the value owns, depth first, in declaration order: a
struct's fields, a tuple's or an array's elements, the live variant of an
enum, each String and `[dyn]` array, and the target of each `box`. Views
and raw pointers own nothing and aren't followed.

```kl flags="--leak-check"
struct Slot { name: String, data: box []u8, tags: [dyn]String }

fn main() {
    var s = Slot { name: format("first"), data: alloc([]u8, 4), tags: [] };
    append(&s.tags, format("a"), format("b"));
    print(s.name, " ", s.tags.len, "\n");
    drop(s);                     // the name, the data, each tag, the array
}
```
```text output
first 2
```
```text stderr
leak check: 0 allocations outstanding (5 allocated, 5 freed)
```

`drop(x)` moves `x`, as `free` does, and `defer drop(x);` works as `defer
free(x);` does. Nothing is dropped unless you call `drop`: there is no
drop at the end of a scope, and `free` stays shallow, so every program
above means what it did. `drop` of a view or a raw pointer is an error
(a view owns nothing; `free` a raw pointer in `unsafe`), and of a value
that owns nothing, an `i64`, a warning that it does nothing.

A type can add cleanup of its own, for what the language can't see (a
handle, memory behind a raw pointer): `impl Drop for T` with `fn
drop(var self)` runs first, when `drop(x)` reaches a value of `T`, and
then the parts are freed. Two rules, both explained in chapter 11:
a `Drop` is never run on the *zero value* (all bytes zero: what `take` and
`alloc` leave behind, so an element emptied with `take` isn't cleaned up
twice), and a type with a `Drop` is an owner, so it moves, and a copy can't
be dropped twice (nor is it `Clone` unless you write an `impl Clone`, which
makes a copy its `drop` can clean up):

```kl fail
struct Conn { id: i64 }

impl Drop for Conn {
    fn drop(var self) {
        print("closing ", self.id, "\n");
    }
}

fn main() {
    let a = Conn { id: 1 };
    let b = a;
    print(a.id, "\n");
    drop(b);
}
```
```text error
error: `a.id` is used here, but `a` was moved
```

## Views

`*T`, `*const T`, `[]T`, `[]const T` and `str` are **views**: they point at
memory something else owns. A view may be a parameter, a local variable or
a temporary, and nothing else: not a struct's field, an enum's value, an
element of an array, a top-level variable, or what a pointer points to.
That is what lets the compiler check views without any annotation: it can
always see where a view came from and where it is used.

```kl fail
struct Window { data: []i32, start: i64 }

fn main() {}
```
```text error
error: the field `Window.data` can't be a view ([]i32)
```

A struct keeps an index instead (where the window starts, and how long it
is), and the view is taken when it is needed; or the struct owns its data
(a `box []T`, a `[dyn]T`).

```kl
struct Window { start: i64, len: i64 }

fn part(xs: []i32, w: Window) -> []i32 { xs[w.start..w.start + w.len] }

fn main() {
    var data: [8]i32 = [0; 8];
    let w = Window { start: 2, len: 3 };
    let v = part(data[..], w);
    v[0] = 5;
    print(v.len, " ", data[2], "\n");     // v's last use, then data's
}
```
```text output
3 5
```

A `str` is the one view that may be kept anywhere, as long as it is
*static*: a string literal, a constant, or a str read from another such
place. `struct Person { name: str }` works for names written in the
program; a str viewing a String or a parameter's text can't be stored:

```kl fail
struct Person { name: str }

fn person(name: str) -> Person {
    Person { name: name }
}

fn main() {}
```
```text error
error: can't store this str in the field `Person.name`: it views `name`, a parameter's text, which may not live as long
```

To keep text that isn't static, use a String: it owns a copy.

An owner **lends** a view wherever one is expected: a `box T` as a `*T` or
`*const T`, a `box []T` or a `[dyn]T` as a `[]T` or `[]const T`, a String
as a `str`. Lending borrows; it doesn't move.

```kl
fn total(xs: []const i64) -> i64 {
    var t = 0;
    for x in xs { t += x; }
    t
}

fn shout(s: str) { print(s, "!\n"); }

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    var s: String = [];
    append(&s, "hey");
    print(total(xs), "\n");              // lends a []const i64
    shout(s);                            // lends a str
    free(xs);
    free(s);
}
```
```text output
6
hey!
```

## A view keeps what it views

While a view is in use, from where it is taken to its last use, what it
views can't be grown, freed, moved or written by anything else; and while a
*writable* view is in use, nothing else may read it either. This is the
mistake it rules out: an `append` that grows an array moves its elements,
and a pointer to one of them would point into freed memory.

```kl fail
fn main() {
    var xs: [dyn]i64 = [];
    defer free(xs);
    append(&xs, 1, 2, 3);
    let first = &xs[0];
    append(&xs, 4, 5);                   // may move the elements
    print(*first, "\n");
}
```
```text error
error: cannot append to `xs` while a view of `xs[..]` is in use
note: the view is taken here
note: and used here, later
```

A view is in use only until its last use, so the same code with the
`print` first is fine; an index stays valid through anything, and a call
may read what it is given to change before it changes it:

```kl
fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    let first = &xs[0];
    print(*first, "\n");                 // its last use
    append(&xs, 4, 5);                   // so this is fine
    append(&xs, xs.len);                 // reads xs before writing it
    let at = 0;                          // an index
    print(xs[at], " ", xs.len, "\n");
    free(xs);
}
```
```text output
1
1 6
```

The details:

- Different fields of a struct are different places: a view of `p.a`
  doesn't stop a write to `p.b`. The elements of one array are one place:
  `&xs[i]` stops `xs[j] = ...`.
- A view made from a view (`&p.next`, `s[2..]`) keeps its source in use too.
- `for x in xs` over a `[dyn]` array, a String or a `box []T` views it for
  the whole loop, so the body can't append to it: loop over the indexes
  (`for i in 0..xs.len`) to do that. A `for` over a fixed array runs over
  a copy.
- A call's arguments are in use for the call: `swap(&x, &x)`, or
  `append(&s, s)` (a String appended to itself), is an error.
- A view of a top-level variable's heap memory (an element of a global
  `[dyn]` array, say) can't be in use across a call of a Kl function, which
  could free or grow it.
- A view argument is in use for its call, and a writable one lets the
  callee write: two arguments can't view the same place if one of them
  is writable, and a view made from a parameter can't be in use across a
  call that is given the parameter.
- What `xs[i]`, `a == b` and a `match` work on is held while their other
  parts run: `xs[grow(&xs)]` and `xs == grow(&xs)` are errors, and a
  `match` with a guard holds what it matches until an arm is chosen, so
  no guard can change it (its variant, or a payload it hasn't bound), and
  a guard can't keep a view of an owner it binds (and `x @ p`'s view `x`
  of the whole value is read-only in the guard); and no guard, whatever
  it binds, may jump out of the `match` (`break`, `continue`, `return`).
  A guard may still change a payload through its own writable binding
  (`E.A(q) if { free(take(&q.b)); false }`): that changes only that
  payload's data, and later arms see it as it now is.
- An index or a slice reads what it indexes first: `v[{ v = w; 0 }..]`
  slices the value `v` had before the bound ran.

## Returning views: the one-input rule

A function may return a view only when **exactly one** of its parameters is
a view it could return a view into: one whose target holds, or is, what the
result points at (a `*i64` parameter can't be what a `str` result views, so
`fn next_word(s: str, at: *i64) -> str` is fine). The result then views
what that argument views, and the argument stays borrowed while the result
is in use. A function with no such parameter may return only a static str.

```kl
fn largest(xs: []const i64) -> *const i64 {
    var best = 0;
    for i in 1..xs.len {
        if xs[i] > xs[best] { best = i; }
    }
    &xs[best]
}

fn main() {
    let nums = [3, 9, 4];
    let p = largest(nums[..]);
    print(*p, "\n");
}
```
```text output
9
```

With two view parameters, the caller couldn't tell which argument the
result views, so the compiler can't check the call:

```kl fail
fn bigger(a: *const i64, b: *const i64) -> *const i64 {
    if *a > *b { a } else { b }
}

fn main() {}
```
```text error
error: `bigger` returns a view (*const i64), but has 2 view parameters it could view (`a`, `b`): callers couldn't tell which one the result views
```

Return an index instead (`largest` uses one inside), a value, or an owner;
or pass one slice of both. And inside the function, the view returned must
view what the parameter views:

```kl fail
fn first(xs: []const i64) -> *const i64 {
    let copy = [xs[0], xs[1]];
    &copy[0]
}

fn main() {}
```
```text error
error: `first` returns a view of `copy`, a local variable, which is gone when `first` returns
```

## Matching owners

`match` on a value the function owns moves its owners into the bindings;
on one reached through a view (`match *e`) it binds views of them. Chapter
7's expression tree does both: `eval(e: *const Expr)` reads a tree through
a view (its `box Expr` values are bound as `*const Expr`), and `release(e:
box Expr)` takes the tree and frees it, moving each operand out.

The same holds at any depth of a nested pattern (chapter 7): each name
inside moves or borrows exactly what the explicit access to that part
would. Out of a local, `match pair { (Entry { key, .. }, n) => ... }` moves
`pair.0.key` alone (a partial move: `pair.1` is still usable); through a
view, `key` is a `str` view of the String, and nothing moves. A guard may
read such bindings but not move them.

## Tuples

A tuple (chapter 2) is an owner when it holds one, and moves; its elements
move out one by one, as a struct's fields do. One holding a view is a view
itself, as an `Option` of a view is (chapter 9): it lives only in locals,
parameters and temporaries, it carries the loans of what it holds, and a
function returns one under the one-input rule. A tuple can't hold both an
owner and a view.

```kl flags="--leak-check"
fn halves(s: str) -> (str, str) {
    let mid = s.len / 2;
    (s[..mid], s[mid..])
}

fn labelled(n: i64) -> (String, i64) {
    var s: String = [];
    append(&s, "item ", n);
    (s, n)
}

fn main() {
    var text: String = [];
    append(&text, "kl rocks");
    let (a, b) = halves(text);      // two views of text's bytes
    print("[", a, "|", b, "]\n");
    append(&text, "!");             // fine: a and b are no longer used
    let t = labelled(3);
    let u = t;                      // t moves into u
    let (name, n) = u;              // u's String moves into name
    print(name, " ", n, "\n");
    free(name);
    free(text);
}
```
```text output
[kl r|ocks]
item 3 3
```
```text stderr
leak check: 0 allocations outstanding
```

While a tuple of views is in use, what it views is borrowed, as for any
view:

```kl fail
fn halves(s: str) -> (str, str) {
    (s[..1], s[1..])
}

fn main() {
    var text: String = [];
    append(&text, "hello");
    let t = halves(text);
    free(text);
    print(t.1);
}
```
```text error
error: cannot free `text` while a read-only view of `text[..]` is in use
```

A `str` a tuple holds is never static, even a literal's: it can't be stored
in a struct's field or a global. And `&t.0` of a tuple holding views is an
error, as `&` of a view is.

## Linked structures: indexes, then `unsafe`

A list or tree whose nodes own their children is a `box` per child, as
above. A structure where something points *back* (a doubly linked list, a
parent pointer) has no single owner for each pointer. The plain way is an
arena: keep the nodes in one `[dyn]` array and link them by index.

```kl flags="--leak-check"
struct Node { value: i64, prev: i64, next: i64 }   // -1: none

struct List { nodes: [dyn]Node, head: i64, tail: i64 }

fn push_back(l: *List, v: i64) {
    let at = l.nodes.len;
    append(&l.nodes, Node { value: v, prev: l.tail, next: -1 });
    if l.tail >= 0 { l.nodes[l.tail].next = at; } else { l.head = at; }
    l.tail = at;
}

fn main() {
    var l = List { nodes: [], head: -1, tail: -1 };
    for i in 1..5 { push_back(&l, i * 10); }
    var i = l.tail;
    while i >= 0 {
        print(l.nodes[i].value, " ");
        i = l.nodes[i].prev;
    }
    print("\n");
    free(l.nodes);
}
```
```text output
40 30 20 10 
```
```text stderr
0 allocations outstanding
```

(Here -1 stands for "no node". Chapter 9's `Option<i64>` says it in the
type: `prev: Option<i64>`, `None` at the ends, and `while let Some(k) = i`
for the walk.)

When indexes won't do, **raw pointers** are the escape hatch: `*raw T` and
`[]raw T` are pointers the compiler doesn't track, so they may be stored
anywhere. `x as *raw T` makes one from any view or owner of a `T` (and `xs
as []raw T` from a slice, a `box []T` or a `[dyn]T`), without moving it.
Following one (`*r`, `r.f`, `r[i]`), turning it back into a view or an owner
(`r as *const T`, `r as box T`), and freeing one can only be done in an
`unsafe { ... }` block, which says "I have checked this myself". Everything
else is checked as usual inside it.

```kl flags="--leak-check"
struct Node { value: i64, next: box Node, prev: *raw Node }

fn main() {
    var head: box Node = null;
    var tail: *raw Node = null;
    for i in 1..5 {
        var n = alloc(Node);
        n.value = i * 10;
        n.prev = tail;
        let raw = n as *raw Node;            // before n moves away
        if tail == null { head = n; } else { unsafe { tail.next = n; } }
        tail = raw;
    }
    var p = tail;                            // backwards, through prev
    while p != null {
        print(unsafe { p.value }, " ");
        p = unsafe { p.prev };
    }
    print("\n");
    while head != null {                     // each node owns the next
        let next = head.next;
        free(head);
        head = next;
    }
}
```
```text output
40 30 20 10 
```
```text stderr
0 allocations outstanding
```

An `unsafe` block that needs none of this gets a warning. Calling C is
`unsafe` too, and raw pointers are how Kl holds memory C owns (chapter 15).

### `unsafe fn`

A function that is only correct when its caller makes sure of something
the compiler can't check is an **`unsafe fn`**: only `unsafe` code (a
block, or another `unsafe fn`) may call it, and its body is `unsafe` code
itself. Its doc comment says what the caller must make sure of. It can't
be a function value, since calling a function value needs no `unsafe`.

```kl
/// The i64 at `p`: `p` must point at a live i64.
unsafe fn peek(p: *raw i64) -> i64 {
    *p                       // the body is `unsafe` code
}

fn main() {
    var x: i64 = 7;
    let p = &x as *raw i64;
    print(unsafe { peek(p) }, "\n");   // x is alive: fine
}
```
```text output
7
```

```kl fail
unsafe fn peek(p: *raw i64) -> i64 { *p }

fn main() {
    var x: i64 = 7;
    print(peek(&x as *raw i64), "\n");
}
```
```text error
error: calling the unsafe fn `peek` needs an `unsafe` block
```

`pub unsafe fn` works in a module like any `pub fn`. Library `c`'s
`c.str` is one (chapter 15).

## What is left to run time

The compiler doesn't make you free what you allocate: an owner that goes
out of scope without being moved or freed is a leak, not an error. The leak
checker finds them. Null pointers and indexes out of range are checked in
every build (they panic). And `unsafe` code is checked by a checked build.

### The leak checker

`klc run --leak-check` (also `klc build --leak-check`) counts every heap block
allocated and freed, and reports at exit on stderr:

```kl flags="--leak-check"
fn main() {
    var p = alloc(i64);
    *p = 5;
    print(*p, "\n");
    forget(p); // given up without being dropped: never freed
}
```
```text output
5
```
```text stderr
leak check: 1 allocations outstanding (1 allocated, 0 freed)
```

It reports on every target, including bare metal. Use it while developing.

### Checked builds

`klc run --checked` (also `klc build --checked`) makes a **checked build**:
the same program, compiled so that a memory mistake panics where it
happens instead of quietly reading or writing the wrong memory. Safe code
can't make one (that is what the rules above are for), so a checked build
is for `unsafe` code, which the compiler doesn't check. It works on every
target, bare metal included, and needs no change to the program. It also
turns on the leak checker.

```kl flags="--checked" exit=101
struct Sensor { id: i64, reading: i64 }

fn main() {
    var s = alloc(Sensor);
    s.reading = 42;
    let keep = s as *raw Sensor;
    print(s.reading, "\n");
    free(s);
    print(unsafe { keep.reading }, "\n");    // s was freed
}
```
```text output
42
```
```text stderr
use after free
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

## Owners in generic code

A generic function (chapter 10) checks its body once, for
every type its callers may give: so a type parameter `T` without the
bound `Copy` is treated as an owner. Using a `T` by value moves it, a
moved `T` can't be used again, and a `T` can't be moved out of an element
or a view (`take`, `swap` and views are the ways, as for a String):

```kl fail
fn twice<T>(x: T) -> (T, T) {
    (x, x)
}

fn main() {}
```
```text error
`x` is moved here after it was moved
`T` isn't `Copy`, so a `T` may own memory
require `T: Copy`, or copy it with `clone(x)` (with `T: Clone`)
```

A generic body can't `free` a `T` (it may own nothing, and what it owns
is freed by the code that knows the type), but it can `drop` one: `drop(x)`
frees whatever this `T` owns (nothing, for an integer). A body that ends
with a `T` it hasn't moved or dropped leaks it for an owner, as the same
code written for a String would: klc warns where that happens ("`a` (a `T`)
is dropped here without being moved"). Give it back to the caller, `drop`
it, or require `T: Copy`.

## The rules in brief

For code without `unsafe`, the compiler guarantees:

- no use of an owner after it moved or was freed, and no double free;
- no view that outlives what it views: a local, a function's frame, the
  elements of an array that grew, memory that was freed or replaced;
- no write through a view while another view of the same place is in use,
  and no read of a place while a writable view of it is.

Left to run time: leaks (`--leak-check`), null and bounds (every build),
and `unsafe` code (`--checked`, which catches its use after free, double
free, stale views and dead frames, except a pointer into a returned frame
once a later call's frame has covered that memory again). Interrupt
handlers can't use the heap at all, for a reason chapter 18 explains.

## Exercises

1. Write a function `range(n: i64) -> [dyn]i64` that returns `0..n` in a
   `[dyn]` array. Who frees it? Run with `--leak-check` and check that you
   get 0 outstanding.
2. Build a `String` of the first ten squares separated by commas, and print
   it. *(Hint: separate by appending `", "` before every element except the
   first.)*
3. In the linked-list example, move `let next = p.next;` after `free(p)`.
   What does the compiler say, and why?
4. Write `fn longest(words: [dyn]String) -> str`. What does the compiler
   say? Change it to take `words: *const [dyn]String`, and explain why
   that works.
5. Make the arena list's `push_back` keep a `*Node` to the old tail across
   the `append`. Read the error, and say what could go wrong at run time if
   it were allowed.
