# 6. Ownership and borrowing

Kl has no garbage collector, and you rarely write a `free`. The compiler
works out where each piece of heap memory is given back, and checks the
rules that make that safe, when it compiles the program, with nothing to
write but the types:

- every piece of heap memory has one **owner** (a `box`, a `[dyn]` array,
  a String), and ownership **moves**: from a variable to another, into a
  function, out of it. An owner is **dropped** where its scope ends: the
  memory it owns is given back, as in Rust (this is often called RAII);
- everything else that points at memory is a **view** (a pointer, a slice,
  a `str`), which *borrows* it: a view can't outlive what it views, and
  nothing may grow, free or write what it views while the view is in use.

So a program can't use memory after giving it back, free it twice, keep a
pointer into a function that has returned, or keep a slice of an array that
grew and moved its elements. What is left to run time: leaks of what the
rules can't see or you gave up on purpose (the leak checker), null pointers
and indexes out of range (every build), and code written in `unsafe` blocks
with raw pointers, for what the rules can't express (a checked build).

The chapter starts with pointers, the heap and the growable types, then
the rules: moves, the automatic drop, the early release (`free`, `drop`,
`defer`), views, and raw pointers and `forget`.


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
    let p: *i64 = null;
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
`alloc([]T, n)` returns a `box []T`, the owner of `n` zeroed elements. A box
is a pointer: `b.field`, `*b` and `b[i]` look through it, and it can be
`null`. What a box holds is as writable as the variable holding the box (as
for a `[dyn]` array's elements), so a box you fill in is a `var`. When the
box goes out of scope, its memory is given back: there is nothing to write
for that.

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

fn sum(head: *const Node) -> i64 {
    var total = 0;
    var p = head;
    while p != null {
        total += p.value;
        p = p.next;
    }
    total
}

fn main() {
    var head: box Node = null;
    for i in 0..4 {
        head = push(head, i * 10);
    }
    print("total ", sum(head), "\n");
}                                  // head is dropped: all four nodes
```
```text output
total 60
```
```text stderr
leak check: 0 allocations outstanding (4 allocated, 4 freed)
```

A struct may refer to itself through a box, as `Node` does: each node owns
the next, so dropping the first node gives back the whole list. `push` takes
the old list, so it moves into the new node's `next`; `sum` only borrows it,
as a `*const Node` (a box lends itself as a pointer). Running out of memory
panics with `out of memory`.

**`box e`** puts a value on the heap in one step: it evaluates `e`, then
allocates a block for its type and moves the value in, a `box T` (Rust's
`Box::new(e)`). `push` above is `box Node { value: v, next: head }`. A box
holds no view (a static `str` aside): `box` of a closure that views a
variable, or of an adapter holding one, is refused, as it could outlive
what it views. `box` is heap use, so not in an interrupt or `every`
handler.

```kl
struct Node { value: i64, next: box Node }

fn main() {
    var head: box Node = null;
    for i in 0..3 {
        head = box Node { value: i, next: head };
    }
    let n = box 5;
    print(head.value, " ", head.next.value, " ", *n, "\n");
}
```
```text output
2 1 5
```

A **trait object** (chapter 11) follows the same rules: a `box dyn Shape`
is an owner (it moves, is dropped where its scope ends through its table,
`drop(b)` drops it early, `take(&b)` leaves `null`), and `*dyn Shape` and
`*const dyn Shape` are views, lent by a `box dyn Shape` as a `box T` lends
a `*T`. `free(b)` of one is refused: `free` is shallow, and what the value
behind it owns can't be seen there; `drop(b)` frees it all.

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
    fill(&squares, 10);
    append(&squares, 100, 121);
    print(squares.len, " elements, first ", squares[0], ", last ", squares[squares.len - 1], "\n");
    squares[0] = 7;                      // elements can be assigned
    var total = 0;
    for x in squares { total += x; }
    print("total ", total, ", capacity ", squares.cap, "\n");
    let tail = squares[10..];            // a []i64 slice
    print(tail.len, "\n");
}                                        // squares is dropped here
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

### The array's methods and borrowing

The methods of chapter 5 (`push`, `pop`, `insert`, `remove`, `swap_remove`,
`truncate`, `clear`, `extend`, `extend_from_slice`, `reserve`) change the
array as `append` does, so they follow its rules. A view of an element, or
of a slice of the array, can't be in use across one that grows it or moves
its elements, as with `append`; reading it afterwards is the error:

```kl fail
fn main() {
    var xs: [dyn]i64 = [];
    xs.push(1);
    let first = &xs[0];
    xs.push(2);
    print(*first, "\n");
}
```
```text error
error: cannot append to `xs` while a view of `xs[..]` is in use
note: the view is taken here
note: and used here, later
```

`extend` from an iterator is a call that gets two views of the array when
the iterator views it (`(0..2).map(|i| v[i])` views `v`), and is refused;
collect first, so that the iterator is used up and the result owns what it
holds:

```kl fail
fn main() {
    var v: [dyn]i64 = [];
    v.push(1);
    v.push(2);
    v.extend((0..2).map(|i| v[i]));
}
```
```text error
error: this call gets two views of `v`, and may write through one of them
note: one is taken here
note: and the other here
```

That is what the result of `collect` is: it owns what it collected and
views nothing, so what the iterator viewed is free again as soon as
`collect` has run. While the adapter is alive, it still is a view, as
chapter 12 says:

```kl flags="--leak-check"
fn main() {
    var s = format("abc");
    let up: [dyn]i64 = (0..3).map(|i| s[i] as i64).collect();
    append(&s, "d");
    print(up, " ", s, "\n");
}
```
```text output
[97, 98, 99] abcd
```
```text stderr
0 allocations outstanding
```

**The receiver must be writable.** The array of a `let`, or of a parameter
that isn't a `*[dyn]T`, is read-only (above), and the error says so, with
the fix. A temporary, `mk().pop()`, is refused too, where Rust accepts it:
put it in a `var` first.

```kl fail
fn mk() -> [dyn]i64 {
    var v: [dyn]i64 = [];
    v.push(1);
    v
}

fn main() {
    let ro: [dyn]i64 = mk();
    ro.pop();
    let t = mk().pop();
}
```
```text error
error: `pop` changes the `[dyn]`, and `ro` is read-only ([dyn]i64)
help: declare `ro` with `var`
error: `pop` changes the `[dyn]` it is called on, and this [dyn]i64 is a temporary value
help: put it in a `var` first
```

**A `[dyn]str` or `[N]str` local may hold strs that aren't static**: one
pushed into it (`push`, `insert`, an element assignment or its literal)
that views a String's bytes or a parameter's text makes it a holder of
views, as Rust's `Vec<&str>` is. klc then keeps it in its function: it is
read (`ws[i]`, `ws.len`, `for w in ws`), pushed to, shortened and cleared,
and refused anywhere else while it holds such a str (a global, a field, a
parameter, `&ws`, `ws.iter()`, a slice, `sort`). `collect()` into a
`[dyn]str` makes one too.

```kl
fn main() {
    let text = format("a bb c");
    var ws: [dyn]str = [];
    ws.push(text[0..1]);
    ws.push(text[2..4]);
    for w in ws { print(w, " "); }
    print(ws.len, "\n");
}
```
```text output
a bb 2
```

**A `[dyn]str`** (a growable array of views of static strings) takes
`push`, `insert`, `truncate`, `clear` and `reserve`, which only move and
drop its elements. `pop`, `remove`, `swap_remove`, `extend` and `extend_from_slice`
give an element out, or copy one, through klc's library, which handles an
element as a type parameter, and a `str` can't be one. They are refused,
with the way round: read the element, then shorten the array.

```kl
fn main() {
    var v: [dyn]str = [];
    v.push("a");
    v.push("b");
    v.push("d");
    v.insert(2, "c");
    print(v, " ");
    let last = v[v.len - 1];
    v.truncate(v.len - 1);
    print(last, " ", v, "\n");
}
```
```text output
["a", "b", "c", "d"] d ["a", "b", "c"]
```

**A `[dyn]` that is a top-level variable** takes `push` and `reserve`.
The other methods call klc's library, and a view of a global's memory
can't be in use across a call of a Kl function ("A view keeps what it views", below), so they are
refused: `swap` it with a local `var`, call the method there, and `swap` it
back.

## String

`String` is the growable string builder. It is a `[dyn]u8` that also formats.
`append` takes the same values `print` does (integers in decimal, bools,
strings, enums) and adds their text:

```kl flags="--leak-check"
fn main() {
    var s: String = [];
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
struct, enum or array that holds one, and any type with a `Drop` (chapter
11). `let`, assignment, passing one to a function, returning it, and
putting it in a struct or an array **move** it: the place it came from is
empty until it gets a new value. Types without owners (numbers, plain
structs and arrays, views) are copied.

```kl flags="--leak-check"
fn total(xs: [dyn]i64) -> i64 {          // takes the array
    var t = 0;
    for x in xs { t += x; }
    t
}                                        // and drops it here

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2, 3);
    let ys = xs;                         // xs moves into ys
    print(total(ys), "\n");              // and ys into total
    xs = [];                             // xs can have a new value
    append(&xs, 4);
    print(xs[0], "\n");
}                                        // the new xs is dropped here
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
}
```
```text error
error: `xs` is used here after it was moved
note: `xs` is moved here
```

Moves are followed into fields, and into what a box holds: `let next =
p.next;` moves the rest of a list out of the node `p` owns, and the node
`p` is then dropped alone, without what was moved out of it.

## Automatic drop

An owner is **dropped** where its scope ends: the memory it owns is given
back, and so is everything that memory owns, depth first, in declaration
order (a struct's fields, an array's elements, the live variant of an enum,
each String, `[dyn]` array and box). A type's own `Drop` (chapter 11) runs
first, then its parts are dropped. You write nothing for this: a program
that only allocates, moves and returns owners has no `free` in it, and
`--leak-check` finds nothing outstanding.

The drop happens on **every way out of the scope**: the end of a block (a
loop body's, each time round), the end of a `match` arm, `return`, `break`,
`continue`, the `?` operator, and the `else` block of a `let ... else`. The
owners are dropped in **reverse order of declaration**, and a `defer` is
run in the same order, by position: one written after a `let` runs before
that variable is dropped, one written before it runs after. A function's
parameters are dropped after its locals, the last parameter first (they
belong to a scope outside the body).

```kl
struct Noisy { id: i64 }

impl Drop for Noisy {
    fn drop(var self) {
        print("drop ", self.id, "\n");
    }
}

fn main() {
    let _a = Noisy { id: 1 };
    let _b = Noisy { id: 2 };
    defer print("deferred\n");
    let _c = Noisy { id: 3 };
    print("end of main\n");
}
```
```text output
end of main
drop 3
deferred
drop 2
drop 1
```

(`Noisy` has a `Drop` only to show drops; its `id` is never zero, for a
reason chapter 11 explains. The `_` of `_a` only tells `klc lint` that the
name is unread on purpose.) A function drops what is live at each way out:

```kl
struct Noisy { id: i64 }

impl Drop for Noisy {
    fn drop(var self) {
        print("drop ", self.id, "\n");
    }
}

fn find(n: i64) -> i64 {
    let _guard = Noisy { id: 1 };
    for i in 0..5 {
        let _item = Noisy { id: 2 };
        if i == n { return i; }
        if i == 1 { continue; }
        print("pass ", i, "\n");
    }
    -1
}

fn main() {
    print(find(2), "\n");
}
```
```text output
pass 0
drop 2
drop 2
drop 2
drop 1
2
```

The `_item` of each pass is dropped at the end of the pass, at `continue`
and at `return`, where `_guard` follows (`let _ =` would drop it at once).

### Moves cancel the drop

What a scope's end drops is what is still there. An owner that was moved
is not dropped (the new owner drops it), and after a **partial move**, such
as `let first = p.a;`, the rest of `p` is dropped, field by field. Assigning
to a place stores the new value, then drops the old one. A value moved on
only some paths is dropped on the others.

```kl
struct Noisy { id: i64 }

impl Drop for Noisy {
    fn drop(var self) {
        print("drop ", self.id, "\n");
    }
}

struct Pair { a: Noisy, b: Noisy }

fn eat(n: Noisy) {
    print("eat ", n.id, "\n");
}                                        // n is dropped here

fn main() {
    let x = Noisy { id: 1 };
    eat(x);                              // x moved: no drop at the end of main
    let p = Pair { a: Noisy { id: 2 }, b: Noisy { id: 3 } };
    let first = p.a;                     // a partial move: p.b is left
    print("moved ", first.id, "\n");
    var v = Noisy { id: 4 };
    v = Noisy { id: 5 };                 // 5 is stored, then 4 is dropped
    print("assigned\n");
}
```
```text output
eat 1
drop 1
moved 2
drop 4
assigned
drop 5
drop 2
drop 3
```

At the end of `main`: `v` (5), then `first` (2), then what is left of `p`,
its `b` (3); `x` and `p.a` were moved.

### Temporaries

A **temporary** is a value that isn't in a variable: a call's result, a
`format(...)`, a literal. One that owns memory and isn't moved anywhere
(into a variable, an argument, a field, a `return`) is dropped at the end of
its statement, in reverse order of creation:

```kl
struct Noisy { id: i64 }

impl Drop for Noisy {
    fn drop(var self) {
        print("drop ", self.id, "\n");
    }
}

fn make() -> Noisy {
    Noisy { id: 9 }
}

fn main() {
    print(make().id, "\n");              // dropped after the `;`
    print("next\n");
    let _ = make();                      // binds nothing: dropped at once
    print("end\n");
}
```
```text output
9
drop 9
next
drop 9
end
```

Some temporaries end sooner, as in Rust 2024: the condition of an `if` or
`while`, the right operand of `&&` or `||`, a block's last expression, a
`match` arm's body and a `match` guard each end their own temporaries (a
condition's, right after it is worked out). An `if let`'s value to match
is not one of them: its temporaries live to the end of the statement, as
a `match`'s do (Rust 2024 drops them before the `else` block; Kl keeps
the order programs had before automatic drop). `let _ = e` binds nothing:
`e`
is worked out, and a temporary is dropped at once, while a place (`let _ =
x;`) stays where it is and isn't moved.

A value moved as an operand, a variable's as well as a temporary's, is
its statement's until what it is given to takes it: when a later operand
leaves early (`f(x, g()?)`, `P { a: x, b: g()? }`, a `return` or `break`
inside it), the value is dropped there, as in Rust.

A view of a temporary can't be used after its statement:

```kl fail
fn first_word(s: str) -> str {
    var n = 0;
    while n < s.len && s[n] != ' ' { n += 1; }
    s[..n]
}

fn main() {
    let w = first_word(format("good ", "day"));
    print(w, "\n");
}
```
```text error
error: this temporary (a `String`) is dropped at the end of the statement while a view of it is in use
note: the view is taken here
note: and used here, later
help: keep it in a variable (`let s = ...;`) and use a view of that
```

One case is made to work. When a `let` takes a view straight from a
temporary, the temporary lives to the end of the block (Rust's **lifetime
extension**), as if it were a hidden variable declared just before:

```kl flags="--leak-check"
fn main() {
    let w: str = format("hello ", 42);   // the String lives to the end of main
    let part = format("abcdef")[..3];    // so does this one
    print(w, " ", part, "\n");
}
```
```text output
hello 42 abc
```
```text stderr
0 allocations outstanding
```

That holds for a `str` made from the String by the `let`'s type, a slice of
it, or a field or an element of a temporary (directly, in a tuple, or as
the value of a block, an `if`/`else` or a `match` arm, at any depth: `let
w: str = if c { format(...) } else { "-" };`), but not through a call, as
`first_word` above shows. In any other statement, an owner that an `if`,
a `match` or a block makes and lends as its value (`show(if c {
format(...) } else { "-" })`) lives to the end of the statement, as the
construct's value does in Rust; a variable the block declares and lends
as its value (`{ let s = ...; s }`) is moved out, to live as long.

### What isn't dropped

- **Views and raw pointers** own nothing.
- **Top-level variables** are never dropped, since they live as long as the
  program (assigning one drops its old value, as for any place).
- **A value given to `forget`**, below.
- **The old value at a raw pointer**: storing through one (`*r = v`,
  `(*r).f = v`, `xs[i] = v` of a `[]raw T`) doesn't drop what was there,
  as Rust's `ptr::write`: the memory may be C's, recycled or not yet
  written, and hold no value at all. To drop an old value, take it out
  first: `take(&*r);` drops it at the `;` (chapter 16); otherwise it
  leaks, at any depth (`(*r).b.name = v`, through a box the memory holds,
  too). Through a view (`*p = v` with `p: *T`) the old value is dropped, as
  for any place, also for a view made from a raw pointer (`r as *T`, `&*r`,
  a `var self` method called on `*r`): klc warns where a writable one is
  made of a type that owns something ("a writable view made from a raw
  pointer: assigning through it drops the old value, so this memory must
  already hold a valid `T`"), since the memory must then hold valid
  values.
- **Anything alive when the program ends by a panic or `os.exit`**: Kl
  doesn't unwind, so nothing runs at a panic.
- **An `os.File`**: it has no `Drop` yet, so `close` it (chapter 14).

### Lists and trees

Dropping a list, a type with one `box` of its own type (`Node`'s `next`), is
a loop, so a long list needs no stack. The box may be reached through a
struct, an enum's value or an `Option` in a field; it must be the last part
of the node that owns anything (and of each struct or enum on the way), so
that the loop drops the parts in the order they are declared. A list whose
box comes before another owning part (`struct N { next: box N, name:
String }`) is dropped by recursion, which keeps that order: the rest of the
list goes before the node's `name`. So is a tree, with more than one box.
Recursion makes one call for each level, so its depth is the tree's height
(or such a list's length). That is a long chain only for a very unbalanced
tree or a long list of that shape, but on bare metal, whose stack is small
(chapter 18), it is worth knowing.

### Iterators and `for`

A `for` over an iterator (chapter 12) moves the iterator into the loop, and
each value `next` gives is moved into the loop's variable: the body owns it,
and it is dropped at the end of each pass unless the body moves it on. When
the loop ends, by running out, `break`, `return` or `?`, the iterator is
dropped with whatever it still holds: the values an `into_iter()` hasn't
given yet, say. A value in hand at a `break` is dropped there, before the
iterator:

```kl
struct Noisy { id: i64 }

impl Drop for Noisy {
    fn drop(var self) {
        print("drop ", self.id, "\n");
    }
}

fn main() {
    var v: [dyn]Noisy = [];
    append(&v, Noisy { id: 1 }, Noisy { id: 2 }, Noisy { id: 3 });
    for n in v.into_iter() {
        print("got ", n.id, "\n");
        if n.id == 2 {
            break;
        }
    }
    print("after\n");
}
```
```text output
got 1
drop 1
got 2
drop 2
drop 3
after
```

An iterator owns no memory for being one, but it **moves** like an owner:
it is never `Copy`, so `let b = a;` and `for x in a` leave `a` without a
value, and a function can't take one out of a view (`it.take(3)` on an
`it: *Fib` is an error: loop over the view, `for x in it`, which advances
it in place, or call `next`). Dropping one whose fields own nothing does
nothing.

## take, swap and clone

An owner can't move out of an element of an array, out of what a view
points to, out of a top-level variable, or out of a value whose type has a
`Drop`: that would leave a hole the compiler can't follow. Three built-ins
do what is needed instead:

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
}                                        // b, a, s, slots are dropped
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

## Releasing early: free, drop and defer

The automatic drop is at the end of a scope. When memory should go back
sooner (a big buffer before a long computation, a loop that runs for the
whole program), release it by hand. Each of these *moves* the owner, so the
automatic drop then finds nothing to do.

**`free(x)`** gives back the one block `x` owns, and nothing it points to
(it is shallow): the loop over a linked list that frees each node, and
leaves the rest of the list to the next turn, is its use. `free(null)` does
nothing. `free` moves, so a second `free` is an error, and so is one that
might happen twice: the compiler follows every way through `if`, `match`,
loops, `break` and `return`.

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

**`drop(x)`** is the deep form, the same drop a scope's end does, at a place
of your choosing: it takes any value by move and frees everything the value
owns, depth first, in declaration order, running each `Drop` first. Views
and raw pointers own nothing and aren't followed.

```kl flags="--leak-check"
struct Slot { name: String, data: box []u8, tags: [dyn]String }

fn main() {
    var s = Slot { name: format("first"), data: alloc([]u8, 4), tags: [] };
    append(&s.tags, format("a"), format("b"));
    print(s.name, " ", s.tags.len, "\n");
    drop(s);                     // the name, the data, each tag, the array
    print("released\n");
}
```
```text output
first 2
released
```
```text stderr
leak check: 0 allocations outstanding (5 allocated, 5 freed)
```

`drop` of a view or a raw pointer is an error (a view owns nothing; `free` a
raw pointer in `unsafe`), and of a value that owns nothing, an `i64`, a
warning that it does nothing.

**`defer stmt;`** runs `stmt` when the enclosing block is left, last
deferred first. That includes `return`, `break` and `continue`. It is for
what no drop does for you: printing, restoring a register, closing an
`os.File` (chapter 14), and `defer free(x);` or `defer drop(x);` is fine
too:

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
statements run. A panic doesn't run them: the process exits. A `defer` that
uses a value uses it when its block ends, so moving the value before that
is an error:

```kl fail
fn consume(xs: [dyn]i64) {}

fn main() {
    var xs: [dyn]i64 = [];
    defer free(xs);
    consume(xs);
}
```
```text error
error: cannot move `xs` here: a deferred statement uses it when the block ends
```

### Drop: cleanup of your own

A type can add cleanup of its own, for what the language can't see (a
handle, memory behind a raw pointer): `impl Drop for T` with `fn
drop(var self)` runs first, when a value of `T` is dropped (by a scope's
end, an assignment or `drop(x)`), and then the parts are freed. Two rules,
both explained in chapter 11: a `Drop` is never run on the *zero value* (all
bytes zero: what `take` and `alloc` leave behind, so an element emptied with
`take` isn't cleaned up twice; a value from `alloc(T)` is cleaned up only
once a field holds something that isn't zero), and a type with a `Drop` is an owner, so it
moves, and a copy can't be dropped twice (nor is it `Clone` unless you write
an `impl Clone`, which makes a copy its `drop` can clean up):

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
}
```
```text error
error: `a.id` is used here, but `a` was moved
```

The `Drop` runs on the whole value, so a part of it can't be moved out
first (Rust's E0509). Take it with `take` or `swap`, which leave the empty
value for the `Drop` to see:

```kl fail
struct Log { name: String }

impl Drop for Log {
    fn drop(var self) {
        print("closing ", self.name, "\n");
    }
}

fn main() {
    let g = Log { name: format("x") };
    let n = g.name;
    print(n, "\n");
}
```
```text error
error: cannot move `g.name` out of `g`: `Log` has a `Drop`, which runs on the whole `Log` when `g` is dropped
help: take it out with `take(&g.name)`, which leaves the empty value for the `Drop` to see, or `swap` it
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
  `[dyn]` array) can't be in use across a call of a Kl function, which could
  free or grow it. (`G.push(f(x))` is fine: its `&G` views `G` itself.)
- A view argument is in use for its call, and a writable one lets the
  callee write: two arguments can't view the same place if one of them
  is writable, and a view made from a parameter can't be in use across a
  call that is given the parameter.
- A view argument taken of a place (`&xs`, `&p.a`, `&xs[0]`, `xs[..]`,
  a box lent) is only reserved until its call (*two-phase*): later
  arguments may read the place, as in `append(&xs, xs.len)`. One made
  through a view that is already there, a view a call returned
  (`&*at(&v, 0)`, `&get(&v).field`) or a view in a variable (`&*r`,
  `&r.field`), keeps what it views in use, writable, until the call
  (through a call's view, that is all of what the call was given): a
  later argument may read that only through the same view (below).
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

An argument made through a view variable, then, may be read alongside
through that variable, not around it:

```kl fail
struct Counter { n: i64 }

fn peek(c: *const Counter) -> i64 {
    c.n
}

fn set(c: *Counter, v: i64) {
    c.n = v;
}

fn main() {
    var c = Counter { n: 1 };
    let r = &c;
    set(&*r, peek(&*r) + 1);              // read through r itself: fine
    set(&*r, peek(&c) + 1);               // r's view of c is in use
}
```
```text error
error: cannot use `c` while a writable view of `c` is in use
note: from this writable view, which is in use until the call
help: work out the later argument first: bind it to a local before the call (`let x = ...;`) and pass the local; or read the place through the same view the argument is made from
```

### Views and drops

A drop frees what a variable owns, so it is a write like `free`: a view of
the variable can't be in use after it. This is the same rule, at the end of
a block, and it refuses a view that would outlive what it views:

```kl fail
fn main() {
    var kept: str = "";
    {
        let s = format("inner ", 1);
        kept = s[..];
    }
    print(kept, "\n");
}
```
```text error
error: `s` is dropped here, at the end of its block, while a view of it is in use
note: the view is taken here
note: and used here, later
help: a view can't outlive what it views: declare `s` in the block where the view is used, or copy out what you need
```

The same goes for the end of a `match` arm (a binding's view used after the
arm), and for a temporary (above): "this temporary (a `String`) is dropped
at the end of the statement while a view of it is in use", whose help is to
keep it in a variable.

A drop that runs a user `Drop` is also a call, and a `Drop` can do
anything, even grow what a top-level variable owns. So a view of a top-level
variable's heap memory can't be in use across a drop of a value whose type
has a `Drop`, as it can't across a call:

```kl fail
var LOG: [dyn]i64 = [];

struct Guard { id: i64 }

impl Drop for Guard {
    fn drop(var self) {
        append(&LOG, self.id);
    }
}

fn main() {
    append(&LOG, 1);
    let first = &LOG[0];
    {
        let g = Guard { id: 7 };
    }
    print(*first, "\n");
}
```
```text error
error: a view of `LOG`, a top-level variable that owns memory, is in use across the `impl Drop for Guard` that dropping `g` runs here, at the end of its block
note: the view is taken here
note: and used here, after the call
```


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

The argument is borrowed from the call on, also when the result goes
straight into another call: a writable result is in use from its call, so a
later argument of that other call can't read what it views, even though an
argument's own view of a place waits for its call (two-phase, above):

```kl fail
fn at(xs: []i64, i: i64) -> *i64 {
    &xs[i]
}

fn add(p: *i64, k: i64) {
    *p += k;
}

fn main() {
    var xs: [dyn]i64 = [];
    append(&xs, 1, 2);
    add(&*at(xs[..], 0), xs[1]);
}
```
```text error
error: cannot use `xs[..]` while a writable view of `xs[..]` is in use
note: from the view `at` returns, which is in use from its call
help: work out the later argument first: bind it to a local before the call (`let x = ...;`) and pass the local
```

Work the later argument out first: `let k = xs[1]; add(&*at(xs[..], 0), k);`.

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
or pass one slice of both; or name the lifetime the result lives for
(Lifetimes, below). And inside the function, the view returned must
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
7's expression tree reads a tree through a view: `eval(e: *const Expr)`
binds its `box Expr` values as `*const Expr`, and nothing moves.

A binding by value is a variable of its arm: it is dropped at the arm's end
unless the arm moves it. What the pattern leaves unbound is still the
matched place's, and is dropped with it (a matched temporary, `match
make() { ... }` or `f()?`, drops the rest at the arm's end). So `match opt
{ Some(s) => free(s), None => {} }` and `match opt { Some(s) => print(s),
None => {} }` both leave nothing behind.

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

A tuple's views are apart, as a function's view parameters are: whatever
gets the tuple may write through one element while it reads through
another. So a tuple can't hold two views of one place when either is
writable, and that is checked where the tuple is made:

```kl fail
fn report(t: (str, *String)) {
    let old = t.0;
    *t.1 = format("replaced");
    print(old, "\n");               // would read freed bytes
}

fn rename(n: *String) {
    let s: str = *n;
    report((s, n));
}

fn main() {
    var name = format("original");
    rename(&name);
    free(name);
}
```
```text error
error: this tuple holds two views of `*n`, and one of them is writable
```

Keep one view of the place in the tuple and make the other from it where
it is used (`report` can read `*t.1` before it writes), or put a copy of
the value in its place. klc follows which views it knows don't conflict
(two elements of one tuple, and what is made from them), so elements
taken out of one tuple and put together again stay apart: `(t.1, t.0)`,
`let (a, b) = t;` then `(b, a)`, through an `Option`'s pattern (`if let
Some((a, b)) = o`), an `if` or a block that gives an element, a name given
an element and swapped with another on some paths only (`if c { let z =
x; x = y; y = z; }`), past an `if` or round a loop that gives the tuple a
new value and the name an element of it, or an element of a sub-tuple;
and an element of a tuple made of another view and an element of `t`,
beside another element of `t` (`let w = (&p.y, t.1);` then `(w.0, t.0)`).
What klc can't tell apart: an element of what a call returns beside an
element of its argument (`(swap(t).1, t.1)`: the result may view any of
what `t` views; Rust refuses it too); an element of a tuple's earlier
value beside one of its new value (`let x = t.0; t = (t.1, t.0);` then
`(x, t.0)`: take the names again after the new value); and names picked
by two separate `if`s on one condition (`let x = if c { t.1 } else { t.0
}; let y = if c { t.0 } else { t.1 };`: klc doesn't follow that both
take the same branch; pick both in one `if`).

A view given to an element later (`t.0 = s`) is checked against what the
tuple holds in the same way, unless it is made from the element it
replaces (`t.0 = next(t.0)`). A tuple may hold two views of one place
for a moment, between element assignments, as in a swap (of two elements
or of any of a larger or nested tuple's, or a rotation):

```kl
fn bump_both(t: (*i64, *i64)) {
    *t.0 += 1;
    *t.1 += 10;
}

fn main() {
    var a = 1;
    var b = 2;
    var t = (&a, &b);
    let x = t.0;
    t.0 = t.1;          // t holds two views of b here,
    t.1 = x;            // and two apart ones again here
    bump_both(t);
    print(a, " ", b, "\n");
}
```
```text output
11 3
```

Using the tuple, or the element that wasn't given the view, while it
holds both is the error ("this gives the tuple `t` two views ..., and the
tuple is used here"); using the element just given the view, or one apart
from both, is not.
## Closures

A closure (chapter 7) is a struct klc makes of what it captures, and the
rules above apply to it as to that struct. A `let` of a small `Copy`
type is copied into it; a `var`, and an owner the body only reads, is
viewed (`&total`, writably if the body writes it); an owner the body uses
by value, or everything under `move`, moves in. So a closure that views a
variable borrows it, from the closure expression to its last call:

```kl fail
fn main() {
    var n = 0;
    var add = |x: i64| n += x;
    print(n, "\n");
    add(1);
}
```
```text error
error: cannot use `n` while a writable view of `n` is in use
```

A closure that holds a view is a view itself, as a tuple holding one is:
a *view closure*, living in locals, parameters and temporaries, `Copy`
(its copies share its loans), never stored, and given only to a function
that only calls it, or whose type parameter admits views (chapter 10). One that holds only copies and moved owners is an
ordinary value: it is an owner when it owns, dropped at its scope's end
with what it owns (in the order the body first used them), or by an
`FnOnce` call; it moves into a function that takes it.

```kl flags="--leak-check"
fn run_once<F: FnOnce() -> i64>(f: F) -> i64 {
    f()
}

fn main() {
    let name = format("door");
    let size = move || name.len;            // owns `name`
    print(run_once(size), "\n");             // moves it in; dropped there
    var count = 0;
    let bump = |by: i64| count += by;      // views `count`: a view closure
    bump(2);
    bump(3);
    print(count, "\n");
}
```
```text output
4
5
```
```text stderr
leak check: 0 allocations outstanding
```

A closure can't hold a view and own something at once (as a tuple
can't), nor view a `var` that is itself a view (`var cur: *Node`: make it
a `let`, which it copies); and it never changes a view it copied, only
writes through it (`*p = 1`, not `p = q`).

### Views that hold closures

A generic struct or enum holding a view closure is a view too: an
iterator adapter (`(0..n).map(|x| x * scale)`, chapter 12), a `Button<F>`
of your own given a closure that views a `var`. It is one view with the
loans of all it holds, as a tuple is: while it may be used, what its
closures view can't change but as they change it; its fields that hold
views are checked apart where it is made, as a tuple's elements are; and a
view of it (`&b`, or a method's `var self`) carries its loans. So a method
may call the closure it holds, and may even replace it through the view,
with a value of the same type (which holds the same views):

```kl
struct Button<F> { on_press: F, presses: i64 }

impl<F: FnMut(i64)> Button<F> {
    fn press(var self, by: i64) {
        self.presses += 1;
        self.on_press(by);
    }
}

fn main() {
    var total = 0;
    var b = Button { on_press: |by: i64| total += by, presses: 0 };
    b.press(2);
    b.press(3);
    let n = b.presses;           // `b`'s last use
    print(n, " ", total, "\n");  // `total` may be read now
}
```
```text output
2 5
```

Such a value lives where views live, never in a field of a declared
struct, an array, a `box` or a global. It may own too: an adapter over
`v.into_iter()` owns the array, is moved and dropped as an owner, and its
loans are a view's; its drop doesn't use the views it holds, so they may
change after its last use, before its scope ends. Every iterator is an
owner (it moves, chapter 12), so a tuple, an `Option`, a `Result` or a
closure can't hold an adapter holding a view (the mixed rule above); one
that owns nothing, a `Button` of a closure, they may.

A value of such a type carries the loans of every closure type it holds,
whatever it holds now: a `Slot<F> { o: Option<F> }` set to `Slot { o:
None }` still carries the loans of its closure type's last evaluation, as
Rust's lifetimes in a type do, so filling it again through a view can't
hide a loan.

## Structs that hold views

A struct's `str` field holds a static str (a string literal, a
constant, or a str read from another struct's field), and every other
view is refused in a field: a struct is a value that may be stored
anywhere, and a view can't be. A struct that should view text it doesn't
own, a lexer walking over a source text, says so on its declaration with
one lifetime, `'a`, after its name, as Rust's does:

```kl
struct Token<'a> { text: str, line: i64 }

/// Words of a text, one at a time, without copying them.
struct Lexer<'a> { src: str, pos: i64, line: i64 }

impl Lexer {
    fn new(src: str) -> Lexer { Lexer { src: src, pos: 0, line: 1 } }

    fn next_token(var self) -> Option<Token> {
        while self.pos < self.src.len && (self.src[self.pos] == ' ' || self.src[self.pos] == '\n') {
            if self.src[self.pos] == '\n' { self.line += 1; }
            self.pos += 1;
        }
        if self.pos == self.src.len { return None; }
        let start = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' && self.src[self.pos] != '\n' {
            self.pos += 1;
        }
        Some(Token { text: self.src[start..self.pos], line: self.line })
    }
}

fn main() {
    let text = format("let x = 42\nprint x");
    var lx = Lexer.new(text);
    let first = lx.next_token();                  // views `text`, not `lx`
    let second = lx.next_token();
    print(first.unwrap().text, " ", second.unwrap().text, "\n");
    while let Some(t) = lx.next_token() { print(" ", t.line, ":", t.text); }
    print("\n");
}
```
```text output
let x
 1:= 1:42 2:print 2:x
```

The mark is usually written once, on the declaration: `Lexer` everywhere
else, `impl Lexer`, `fn f(lx: *const Lexer)` (a signature may name it,
`Lexer<'a>`: Lifetimes, below). The mark says that the struct (or enum,
`enum Tok<'a> { Word(str), Num(i64) }`) is a **view struct**: its `str` fields may hold
any str, and its other fields may be views (`[]const T`, `*T`, `Option<str>`,
another view struct). A static `str` beside the views is a field of an
unmarked struct inside it (`info: Info` with `struct Info { name: str }`).

A view struct is a view itself, one with the loans of all it holds, as a
tuple is. So it lives where views live: in locals, parameters and
temporaries, and in other view structs, tuples, `Option`s and `Result`s
there, and in owners that are views themselves (below: a `[dyn]`, an
array, a `box`), never in a global or a field of an unmarked struct; and
while it may be used, the text it views can't change, move or be freed. Keep indexes into the text, or a String, where
a value must be stored.

### Methods on a view struct

A method takes the struct through a view, as any method does (`self`,
`var self`); the view carries the loans of what the struct holds. What a
method returns is decided from its body:

- a view of what the struct **holds** (`self.src[start..self.pos]` above,
  or a view made through it, `&self.v[0]`) views the text, not the
  struct: `first` and `second` above both live while `lx` advances (Rust's
  `-> Option<Token<'a>>`);
- a view of the struct's own fields (`&self.pos`) views the struct, and
  keeps it borrowed while it is used (Rust's `-> &i64`).

The editor's hover on a method says which ("its result views what `self`
holds").

Through a view, a view field may take only a static str or a copy of what
that same field holds, resliced: `self.src = self.src[n..]` advances a
lexer, `*self = Lexer { src: self.src[1..], pos: 0, line: 1 }` restarts
one. Anything else is refused, since whoever lent the view knows only the
loans the struct carried:

```kl fail
struct Rest<'a> { s: str }

impl Rest {
    fn set(var self, t: str) { self.s = t; }
}

fn main() {
    let a = format("one");
    var r = Rest { s: a[..] };
    let b = format("two");
    r.set(b[..]);
    print(r.s, "\n");
}
```
```text error
error: can't store `t` in `self.s`: through `self`, a `Rest` may only take views of what it holds
```

A local view struct is assigned whole instead (`r = Rest { s: b[..] }`),
which replaces its loans; assigning one of its fields (`r.s = b[..]`) adds
the new value's to its old ones, as for a tuple.

One store more is allowed: a part may take what **another of its parts**
holds, through the function's own view parameter, when the struct holds
no writable view. That is the lexer's peek, which keeps the next word in
a field of its own:

```kl
struct Lexer<'a> { src: str, pos: i64, peeked: Option<str> }

impl Lexer {
    fn next_word(var self) -> Option<str> {
        if self.pos >= self.src.len { return None; }
        let s = self.pos;
        self.pos += 1;
        Some(self.src[s..s + 1])
    }

    fn peek(var self) -> Option<str> {
        if self.peeked.is_none() { self.peeked = self.next_word(); }
        self.peeked
    }

    fn next(var self) -> Option<str> {
        if self.peeked.is_some() { return take(&self.peeked); }
        self.next_word()
    }
}

fn main() {
    let t = format("abc");
    var lx = Lexer { src: t, pos: 0, peeked: None };
    print(lx.peek().unwrap(), lx.peek().unwrap(), lx.next().unwrap(), lx.next().unwrap(), "\n");
}
```
```text output
aaab
```

`self.a = self.b` of two read-only fields, `swap(&self.a, &self.b)` and
`self.o1 = take(&self.o2)` of `Option`s are such stores too. A function
that makes one **stores across its parameter's parts**; one that calls
such a function (directly or further down) counts as making it too (the
editor's hover says which). Their callers forget what they knew of the
parts of whatever they lend them: a tuple holding the lexer
beside a writable view, read apart after the call, is then judged by all
the loans it holds (`t.0` and `t.1` as one). Where the store isn't
allowed, the error says why:

- through a view of a local (`let q = &lx; q.peeked = ..`), of a part
  (`let q = &self.lx`), or a view the struct holds (`self.sv.r1 =
  self.sv.r2`): call a method of the struct that does it instead;
- in a struct that also holds a writable view (or a type parameter,
  which may be one): keep the writable view in an outer struct, beside
  the lexer;
- in a closure's body, a trait's method (`impl Iterator`'s `next`, a
  `Drop`, a provided body) or an `export fn`, or as a function value (a
  local's, a global's or a constant's): their callers can't see the
  store, so it isn't allowed there yet, nor a call of a function that
  makes one, even one that peeks only a lexer of its own;
- a value read through a view the struct holds (`self.x =
  self.sv.r1`), a view made through what a part holds (`self.p =
  &self.r2[0]`), and a whole store of a non-literal value (`*self =
  flip(self)`: assign the fields instead).

A view of a view struct may be read but not written through when it is
read-only, at any depth: through a `*const Lexer` (or `self`), a field
that is a `*[dyn]i64` reads as a `*const [dyn]i64`, and a copy of a view
struct holding a writable view can't be taken out of it (take `var self`
to write).

A view struct whose drop runs a `Drop` of the program's (its own, or a
field's at any depth) uses what it views when it is dropped, so the text
must last to its scope's end (Rust's drop check). Without one, its drop
uses nothing: the text may change after its last use.

### Views kept in owners

An owner may hold views (milestone LT-S): a `[dyn]` of view structs, a
fixed array or a `box` of one, a `[dyn]` of views (`[dyn]*const T`,
`[dyn]*[dyn]i64`), an `Option` or tuple holding an owning view struct.
Such an owner is a view too, with the loans of everything it holds, so it
lives where views live (locals, parameters, results, marked structs'
fields; never a global, an unmarked struct's field, a raw pointer or a
`box dyn`), and while it may be used, what it views can't change, move or
be freed:

```kl
struct Word<'a> { text: str, at: i64 }

fn longest(ws: *const [dyn]Word) -> str {
    var best = ws[0].text;
    for w in ws {
        if w.text.len > best.len {
            best = w.text;
        }
    }
    best
}

fn main() {
    let src = format("the quick brown fox");
    var words: [dyn]Word = [];
    var start = 0;
    for i in 0..src.len + 1 {
        if i == src.len || src[i] == ' ' {
            words.push(Word { text: src[start..i], at: start });
            start = i + 1;
        }
    }
    let l = longest(&words);
    print(words.len, " words, the longest: ", l, "\n");
    for w in &words {
        print(w.at, ":", w.text, "\n");
    }
}
```
```text output
4 words, the longest: quick
0:the
4:quick
10:brown
16:fox
```

```kl fail
struct Word<'a> { text: str, at: i64 }

fn main() {
    var src = format("one two");
    var words: [dyn]Word = [];
    words.push(Word { text: src[0..3], at: 0 });
    append(&src, " three");
    print(words[0].text, "\n");
}
```
```text error
error: cannot append to `src` while a read-only view of `src[..]` is in use
```

Values go in where the owner is a local: `push`, `insert`, `append`,
`words[i] = w`, `words[0].text = t`, `b.f = t` for a `b: box S`; each
adds the value's loans to the local's. The views an owner holds are one
holder, so a value given it must not overlap what it already holds where
one of the two is writable (`ps.push(&x); ps.push(&x)` with `ps:
[dyn]*i64` is refused: two writable views of `x`, Rust's E0499). Through
a view of the owner (`w: *[dyn]Word<'a>`) a value goes in when its lifetime
outlives the owner's elements' (a setter, below: `fn add<'a>(w:
*[dyn]Word<'a>, x: Word<'a>) { w.push(x); }`). `swap` of two local
owners exchanges their values and loans; `take` of one gives its value
and loans and leaves it empty; `swap` through a
view of one, `pop`, `remove`, `swap_remove`, `extend`, `into_iter()` and
`for x in words` by value are refused: loop over `&words` (each `w` is a
view of an element, holding what the owner holds, so `for x in &ws {
x.v.push(1); }` writes through the view each element holds, as
`ws[i].v.push(1)` does), and read an element before shortening the array
with `truncate`. A view of an element is made
only of a view struct or an owner: over a `[dyn](str, i64)`, a
`[dyn]Option<str>` or a `[dyn]*const T`, go through the indexes and copy
each element (`for i in 0..v.len { let x = v[i]; .. }`; an element that
owns is matched in place, `match v[i] { .. }`, or read by its parts,
`v[i].0`), and so over a slice of view structs too (`for i in 0..s.len
{ let w = &s[i]; .. }`). Through a read-only view of an owner (`*const
[dyn]W`, `[]const W`), everything its elements reach is read-only, as
through a `*const` of a view struct: a `match` binds an element's parts
read-only (`match b[0] { Some(W { w }) => w.len, None => 0 }`), and
refuses to bind a `W` that holds a writable view whole (`Some(x)`).

A `*dyn Tr` or `*const dyn Tr` may view a view struct or enum (not a `box dyn`,
which is `'static`): the object holds the struct's place and what it
holds, and what a call through it returns views all of that.

### A lexer inside a parser

A parser holding the lexer **by value** (`struct Parser<'a> { lx: Lexer,
.. }`) gives tokens that view only the text, so they live while the
parser advances. Holding a view of a lexer (`lx: *Lexer`) works too, but
then each token also keeps the lexer borrowed, so the lexer itself can't
be read while one is used. Peeking at the next token without consuming
it is a copy of the lexer, advanced: `fn peek(self) -> Option<Token> {
var c = *self; c.next_token() }` (a struct of `str`s may be copied out of
`*self`), or a token kept in the lexer's own field (`self.peeked =
self.next_token()`, the peek above) when the lexer holds no writable view.
The parser may hold a writable view (an output array) beside the lexer:
`self.lx.peek()` stores across the lexer's parts, not the parser's.

## Lifetimes

Most functions need no lifetime written: the one-input rule above says
what a result views, and a method of a view struct returns what the
struct holds when its body does. Where a signature says more than the
rule can, it names **lifetimes**, as Rust does.

### What a lifetime is here

A view carries **loans**: the borrows of what it views, which stay in
force while the view is in use. A lifetime names a set of those loans in a
signature. A parameter `x: str<'a>` says that what `x` views is borrowed
for `'a`, and a result `-> str<'a>` says that the result keeps borrowed
what the arguments of lifetime `'a` view, and nothing else. The caller
works out the borrows from the signature alone, and the body is checked
against it: the result may be made only from views of lifetime `'a` (or
one that outlives it), or be static.

### Where one is written

A lifetime is declared in the generics of a function (`fn f<'a, 'b: 'a>`;
lifetimes come first, before the type parameters; `'b: 'a` says `'b`
outlives `'a`) or of a struct or enum (`struct Lexer<'a>`), and written
at a view:

```text
*'a T    *'a const T    []'a T    []'a const T      after the sigil
str<'a>    Lexer<'a>                                  as an argument
'static                                               lives as long as the program
'_                                                    the same as writing none
```

`T: 'a` among a function's bounds is read and ignored. A lifetime is
written in the signatures of functions and of inherent methods, and in the
fields and `impl` of the struct that declares it; in a body, lifetimes are
worked out, and `'_` there means nothing.

A result of lifetime `'a` may view what any parameter of lifetime `'a`
views, so a function may return a view of one of two parameters:

```kl
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> {
    if x.len >= y.len { x } else { y }
}

fn first<'a>(x: str<'a>, sep: str) -> str<'a> {
    var i = 0;
    while i < x.len && x[i] != sep[0] { i += 1; }
    x[..i]
}

fn main() {
    let a = format("alpha,beta");
    var w = "";
    {
        let sep = format(",");
        w = first(a[..], sep[..]);          // views `a` only: `sep` may go
    }
    let b = format("gamma");
    print(longest(w, b[..]), " ", w, "\n");
}
```
```text output
alpha alpha
```

Each caller keeps borrowed what the result's lifetime names: `longest`'s
result keeps both arguments, `first`'s only the first. As in Rust, the
caller of `longest` can't use the result after either argument is gone:

```kl fail
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> {
    if x.len >= y.len { x } else { y }
}

fn main() {
    let a = format("aaa");
    var r = "";
    {
        let b = format("b");
        r = longest(a[..], b[..]);
    }
    print(r, "\n");
}
```
```text error
error: `b` is dropped here, at the end of its block, while a view of it is in use
note: and used here, later
```

A lifetime written `'b: 'a` outlives `'a`, so a view of lifetime `'b` may
be returned where `'a` is wanted:

```kl
fn first_or<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> {
    if x.len > 0 { x } else { y }
}

fn main() {
    let a = format("");
    print(first_or(a[..], "fallback"), "\n");
}
```
```text output
fallback
```

### Lifetimes of view structs

A view struct has one lifetime, `'a`, declared after its name (or two:
"Two lifetimes", below). Its fields
may name it (`str<'a>`), and a use of the struct may name it too:
`Lexer<'a>`. A function that names the struct's lifetime in its result
returns what the lexer holds, not the lexer itself, so the lexer may
advance while the result is in use:

```kl
struct Lexer<'a> { src: str, pos: i64 }

fn src_of<'a>(lx: *const Lexer<'a>, other: str) -> str<'a> {
    lx.src
}

fn advance(lx: *Lexer) {
    lx.pos += 1;
}

fn main() {
    let text = format("abc");
    var lx = Lexer { src: text[..], pos: 0 };
    let other = format("zzz");
    let s = src_of(&lx, other[..]);         // views `text`, not `lx`, not `other`
    advance(&lx);
    print(s, " ", lx.pos, "\n");
}
```
```text output
abc 1
```

In `impl Lexer` the struct's lifetime is bound already, and its methods may
name it; `impl<'a> Lexer<'a>` says the same, as in Rust:

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl<'a> Lexer<'a> {
    fn new(src: str<'a>) -> Lexer<'a> { Lexer { src: src, pos: 0 } }

    fn word(var self) -> str<'a> {
        let s = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' { self.pos += 1; }
        let w = self.src[s..self.pos];
        if self.pos < self.src.len { self.pos += 1; }
        w
    }
}

var KEPT: [dyn]str = [];

fn keep(name: str<'static>) {
    KEPT.push(name);
}

fn main() {
    let text = format("one two");
    var lx = Lexer.new(text[..]);
    let a = lx.word();
    let b = lx.word();                      // `a` lives on: it views `text`
    print(a, "+", b, "\n");
    keep("constant");
    print(KEPT[0], "\n");
    KEPT = [];
}
```
```text output
one+two
constant
```

`'static` is the lifetime of what lives as long as the program (string
literals, constants). A `str<'static>` parameter may be kept in a global,
and its callers may pass only static text:

```kl fail
var KEPT: [dyn]str = [];

fn keep(name: str<'static>) {
    KEPT.push(name);
}

fn main() {
    let s = format("a");
    keep(s[..]);
}
```
```text error
error: can't store this str in `keep`'s `'static` parameter `name`: it views a String's bytes, which may not live as long
```

A written `'static` is read on a whole `str` parameter, which the body
may keep, as above. On a view struct's lifetime (`*const Lexer<'static>`)
it binds the callers, who must pass a struct holding only static text, and
lets the result be `'static`: it outlives the struct.

```kl
struct Lexer<'a> { src: str, pos: i64 }

fn source(l: *const Lexer<'static>) -> str<'static> {
    l.src
}

fn main() {
    var s = "";
    {
        let l = Lexer { src: "static text", pos: 0 };
        s = source(&l);                    // `l` may go: `s` views static text
    }
    print(s, "\n");
}
```
```text output
static text
```

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

fn source(l: *const Lexer<'static>) -> str<'static> {
    l.src
}

fn main() {
    let t = format("not static");
    let l = Lexer { src: t[..], pos: 0 };
    print(source(&l), "\n");
}
```
```text error
error: what `source`'s parameter `l` holds is `'static`, but this holds a view of `t[..]`, which may not live that long
```

The body itself still treats what the struct holds as a parameter's, as
it does the text in an `Option` or a tuple parameter
(`Option<str<'static>>`): `KEPT.push(l.src)` is refused ("it views the
text `l` holds, which may not live as long"); return it as a `str<'static>`
and let the caller keep it. A function with a `'static` parameter can't
be a function value, nor a global's or a constant's (`fn(str)` can't say
`'static`): call it, or wrap it in a closure.

### Two lifetimes

A struct or enum may declare two lifetimes, for views that live for
different times: a parser's input text and the output it writes to, a
record's name and its data. Each view a field holds is written with one
of them. A function or method that reads one part names the lifetime it
returns, and what it returns may outlive the other part's text:

```kl
struct Two<'a, 'b> { x: str<'a>, y: str<'b> }

fn first<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {
    t.x
}

fn main() {
    let long = format("kept");
    var r = "";
    {
        let short = format("gone");
        let t = Two { x: long[..], y: short[..] };
        r = first(&t);                      // `r` views `long` only
        print(t.y, " ");
    }
    print(r, "\n");                         // `short` is gone; `r` is fine
}
```
```text output
gone kept
```

A local's part is read the same way (`r = t.x` above views `long` only),
and so is a part of a constructor's or a method's result (`fn mk<'a,
'b>(x: str<'a>, y: str<'b>) -> Two<'a, 'b>`, `fn flip(self) -> Two<'b,
'a>`). Each lifetime is checked apart: a function can't return the `'b`
part where it promised `'a`, unless it declares `'b: 'a`:

```kl fail
struct Two<'a, 'b> { x: str<'a>, y: str<'b> }

fn first<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {
    t.y
}

fn main() {
    let t = Two { x: "x", y: "y" };
    print(first(&t), "\n");
}
```
```text error
error: `first` returns a view of `t.y`, which lives for `'b`, but its result lives for `'a`
```

The message names every part of the lifetime (`t.{y, z}` when two fields
are `'b`): a lifetime covers all of them.

A use writes both lifetimes, or none (`Two`, `*const Two`: each gets one of
its own); `impl<'a, 'b> Two<'a, 'b>` and `impl Two` name them for the
methods, and `impl<'p, 'q> Two<'q, 'p>` binds them by position. With
nothing written, a function returning a view of a two-lifetime struct must
say which one (`fn x_of(t: *const Two) -> str` is refused: write `fn
x_of<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a>`). A method returning a
view with nothing written returns the receiver's own, as in Rust, so the
receiver stays borrowed while the result is in use. A trait's method (an
`impl Show for Two`) takes no lifetime: its result views all the receiver
holds, of both lifetimes.

What a local holds follows what is stored in it, part by part. After `let
tmp = v.x; v.x = v.y; v.y = tmp;`, `v.y` holds what `v.x` held, and a read
of `v.y` holds only that. Rust gives each field one lifetime for good, so
it refuses a read of `v.y` after `v.x`'s old text is gone; Kl accepts it.
The same program with a struct of one lifetime, or a tuple, is refused by
Kl too: those are read whole, all their views at once.

Each part of such a struct holds views of one lifetime, or is split by
value into parts that do (fields, tuple elements, a nested struct's or
enum's parts); each lifetime is written on some view. These aren't in Kl
yet, and are refused where they are written:
- a third lifetime, or a bound between the two (`struct P<'a, 'b: 'a>`);
- a part holding both lifetimes in one place: a view of a struct with
  another lifetime (`lx: *'p Lexer<'a>`), an owner or `Option` of a
  two-lifetime struct; so a parser keeping its nodes in an arena, `arena:
  *'b [dyn]Node<'a>`, waits for a later version;
- `impl<'a> Two<'a, 'a>`, and a lifetime in an associated type of a
  two-lifetime struct's trait `impl`;
- `-> Self` in an `impl<'a, 'b>` whose parameters have both: write `->
  Two<'a, 'b>`.

A two-lifetime struct inside a tuple, an `Option` or an owner given to a
function is checked whole: what is read out of it lives only as long as
both lifetimes. A function returning a view of one (`-> *'v const Two<'a,
'b>`) isn't accepted yet, as with one lifetime: its result would have to
live for `'v`, `'a` and `'b` at once. Through a view (`var self`), a part may take another part's
view of the same lifetime (`self.a = self.b`), never one of the other
lifetime.

### What an unwritten lifetime means

Where no lifetime is written (or `'_` is), the compiler gives one. Each
parameter has a lifetime for its own value, and, when it is a view of a
view struct (`*const Lexer`), one more for what that struct holds. The
result's lifetime is chosen like this:

| the signature | the result's lifetime |
| --- | --- |
| one parameter could be viewed (the one-input rule) | that parameter's |
| the same, and it is a view of a view struct whose held views the body returns | the struct's (what it holds), so the struct may change while the result lives |
| several could be viewed, one of them `self` of a method | `self`'s (Rust's third elision rule) |
| several could be viewed, none is the receiver | an error: name the lifetime |
| none could be viewed | `'static` (a `str` result must then be static) |
| a `str` behind a view, or in an array, a slice or a `[dyn]` | `'static` |
| `box dyn Tr` | `'static`, which may be written: `box dyn Tr + 'static`; in a body, inferred; `+ 'a` may be written on a parameter's or the result's (chapter 11) |

The first two rows are what a method of a view struct does without any
lifetime written: it returns what the struct holds when its body returns
only that, and views the struct otherwise. (Rust's elision always gives
the receiver's lifetime, so its twin of the next example is refused: `a`
would keep `lx` borrowed.)

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn new(src: str) -> Lexer { Lexer { src: src, pos: 0 } }

    fn word(var self) -> str {
        let s = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' { self.pos += 1; }
        let w = self.src[s..self.pos];
        if self.pos < self.src.len { self.pos += 1; }
        w
    }
}

fn greeting() -> str { "hello" }

fn tail(x: str<'_>) -> str<'_> { x[1..] }

fn main() {
    let text = format("one two three");
    var lx = Lexer.new(text[..]);
    let a = lx.word();
    let b = lx.word();                      // `a` lives on: `word` returns what `src` holds
    print(a, "+", b, " ", tail(a), " ", greeting(), "\n");
}
```
```text output
one+two ne hello
```

### When to write one

- **Two parameters could be viewed** and the result views one of them, or
  both (`longest`): name the lifetime on the result and on the parameters.
  A method whose receiver is one of them needs none if the result views
  the receiver's; to return a view of another parameter, name it:

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn pick(self, other: str) -> str { other }
}

fn main() {}
```
```text error
error: `Lexer.pick` returns a view of what `other` views, but its result's elided lifetime is `self`'s
help: name the lifetime the result lives for, on `other` and the result
```

- **A result held through a parameter that isn't the receiver**
  (`src_of` above): name the struct's lifetime on the parameter and the
  result, since another parameter could be viewed too.
- **A `'static` parameter**, to keep it in a global (`keep` above).

### The messages

With two candidates and no lifetime written, the compiler asks for one,
and shows the signature it would take:

```kl fail
fn pick(x: str, y: str) -> str {
    x
}

fn main() {}
```
```text error
error: `pick` returns a view (str), but has 2 view parameters it could view (`x`, `y`): callers couldn't tell which one the result views
help: or name the lifetime the result lives for, on the result and on the parameters it may view: `fn pick<'a>(x: str<'a>, y: str<'a>) -> str<'a>`
```

Returning a view the signature doesn't allow is an error in the body, with
the lifetimes as the compiler numbers the unwritten ones (`'1`, `'2`, by
parameter):

```kl fail
fn pick<'a>(x: str<'a>, y: str) -> str<'a> {
    y
}

fn main() {}
```
```text error
error: `pick` returns a view of what `y` views, which lives for `'1`, but its result lives for `'a`
help: give `y` the result's lifetime, or declare that its lifetime outlives the result's (`'b: 'a`)
```

A lifetime a signature uses is declared in its generics:

```kl fail
fn pick(x: str<'a>) -> str<'a> {
    x
}

fn main() {}
```
```text error
error: `'a` isn't declared: add it to the function's generics, `fn pick<'a>`
```

### Setters

A method may store another value's views through `self` when the value's
lifetime outlives what `self` holds: name it with the struct's lifetime,
as Rust does.

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn reset(var self, text: str<'a>) { self.src = text; self.pos = 0; }
}

fn main() {
    let a = format("first");
    let b = format("second");
    var lx = Lexer { src: a[..], pos: 0 };
    lx.reset(b[..]);
    print(lx.src, "\n");
}
```
```text output
second
```

The call keeps `lx` holding `b`'s view as well as `a`'s, so neither may
change or go while `lx` is used:

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn reset(var self, text: str<'a>) { self.src = text; self.pos = 0; }
}

fn main() {
    let a = format("first");
    var lx = Lexer { src: a[..], pos: 0 };
    {
        let b = format("second");
        lx.reset(b[..]);
    }
    print(lx.src, "\n");
}
```
```text error
error: `b` is dropped here, at the end of its block, while a view of it is in use
```

A parameter whose lifetime is elided (`text: str`) can't be stored there:
its lifetime isn't known to outlive `'a`. The same holds for a free
function (`fn put<'a>(l: *Lexer<'a>, t: str<'a>)`), for one storing a
writable view (`t: *'a [dyn]i64`), for a store across a two-lifetime
struct's lifetimes under a bound (`'b: 'a`), and for a push through a
view of an owner (`w: *[dyn]Word<'a>`). Nothing marks such a function: the
compiler finds the store, and a caller assumes the function may store
any argument whose lifetime outlives the place, as Rust's signature says
(hover shows it). Such a function is called only directly: not through a
function value, and not from a closure or a trait's method on what they
capture or receive. A store through a local view (`let q = &lx; q.src =
t[..]`) is followed in the same function.

### Pointers to views

`&x` of a `str` variable, of a view struct's `str` or `Option` field, of
a tuple, `Option` or `Result` variable holding read-only views, or of a
read-only view variable (`&p`, `p: *const [dyn]i64`) is a view of a view:
what it points to holds views, and a store through it is followed as a
setter's is. A function takes one where its signature names the lifetime
of what it points to (`*str<'a>`):

```kl
fn bump<'a>(p: *str<'a>) { *p = (*p)[1..]; }

fn main() {
    let t = format("abc");
    var x = t[..];
    bump(&x);
    print(x, "\n");
}
```
```text output
bc
```

Such a view goes only where that lifetime is followed: it can be read
through (`*q`), reborrowed (`&*q` is one too), kept in a local whose type
isn't written, given to a direct call whose parameter names the
lifetime, and returned where the result names it. `swap(&a, &b)` of two
variables exchanges their texts and what they view. It can't be captured
by a closure, put in a tuple, `Option` or struct, given to a function
value, a `dyn` call or a parameter whose `str` is `'static` (`fn keep(p:
*str)`), be a `break` value, or be cast to a raw pointer:

```kl fail
fn keep(p: *str) {}

fn main() {
    var x: str = "a";
    keep(&x);
}
```
```text error
error: this view is a view of a variable's text or views (plan §38.35, F8): it can go only to a function that names its lifetime (`p: *str<'a>`), and this parameter's doesn't
```

A view of static storage (`&ws[0]` of a `[dyn]str`, a plain struct's
field, a global) can't go where text may be stored through it
(`fn put<'a>(p: *str<'a>, ..)`), nor be mixed with such views in one
variable or `swap`. Such a lifetime is only at the top of a parameter or
the result: `(*str<'a>, i64)` is "not yet", and so is a pointer to a
writable view (`**[dyn]i64`).

Not yet, where Rust takes them: `swap(q, r)` or `take(q)` through such
views kept in variables or parameters (swap the variables themselves:
`swap(&a, &b)`); a local whose type is written (`let p: *str = &x;`: a
written `*str` in a body points to static text; leave the type out); a
function that gives back its parameter (`fn id<'a, 'b>(p: *'b str<'a>)
-> *'b str<'a> { p }`), as for view structs; and a function whose
signature names such a lifetime as a function value (`let g = bump;`):
call it directly.

### Not yet

This version takes one or two lifetimes per struct or enum, and the forms
below are refused with a message that says they aren't there yet. Each is
a known limitation, not a rule.

- Three lifetimes in a struct or enum, and two in one place (above):

```kl fail
struct Three<'a, 'b, 'c> { x: str<'a>, y: str<'b>, z: str<'c> }

fn main() {}
```
```text error
error: `'c` is a third lifetime: a struct or enum with more than two lifetimes isn't in Kl yet
```

- Lifetimes in a trait's methods; `+ 'a` on a trait object anywhere but
  at the top of a function's parameter or result (a field's, an
  `Option<box dyn Tr + 'a>`, a generic function's):

```kl fail
trait Tr {
    fn f<'a>(self, x: str<'a>) -> str<'a>;
}

fn main() {}
```
```text error
error: `'a` on a trait's method: Kl doesn't take a lifetime there yet
```

- A written lifetime on a `str` kept in storage (`[dyn]str<'a>`, or `*str<'a>`
  inside a tuple or a field): such a `str` is static.

```kl fail
fn f<'a>(x: (*str<'a>, i64)) {}

fn main() {}
```
```text error
error: `'a` on a `str` kept in storage: Kl doesn't take a lifetime there yet
```

- A lifetime in a global's type, in a `fn` type, in a `where` clause's
  type or a bound's arguments (`where *'a const T: Copy`), and `'static` in
  a struct's field; a bound `'x: 'static` (write `'static` instead).
- A store into a parameter's target in a trait's method, a closure or an
  `export fn`, and a function value of a setter (above).
- A store through a `for` loop's view of an owner's elements (a setter's
  `x.set(t)`, or `x.f = t`): the next element's view is made through the
  stored view, and klc can't tell the elements apart. Index the owner
  instead: `for i in 0..xs.len { xs[i].set(t); }`.
- A value a call computes stored by a setter (`p.f = pick(t, u)`): store
  one of the parameters' own views, or a copy of one.

Some forms are errors outright: a lifetime on a `box` or a raw pointer.

A `where` clause takes a type parameter's lifetime bound as the generics
do: `where T: 'a` is read and ignored, as `T: 'a` is (its lifetime must be
declared):

```kl
fn first<'a, T>(xs: []'a const T) -> *'a const T where T: 'a + Ord {
    &xs[0]
}

fn main() {
    let xs = [3, 1];
    print(*first(xs[..]), "\n");
}
```
```text output
3
```

A bound between lifetimes is written in the generics (`fn pick<'a, 'b:
'a>`), not in a `where` clause, where the parser expects a type:

```kl fail
fn pick<'a, 'b>(x: str<'a>, y: str<'b>) -> str<'a> where 'b: 'a {
    y
}

fn main() {}
```
```text error
error: expected a type, found label `'b`
```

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
}                                            // head is dropped: each node owns the next
```
```text output
40 30 20 10 
```
```text stderr
0 allocations outstanding
```

An `unsafe` block that needs none of this gets a warning. Calling C is
`unsafe` too, and raw pointers are how Kl holds memory C owns (chapter 16).

### Raw pointers and `forget`

A raw pointer is never dropped, and it doesn't stop its owner from being
dropped. If a raw pointer is made from a local owner, and the owner is
dropped at its scope's end, the pointer is left pointing at freed memory.
klc can see the usual forms of this, and warns where the drop is:

```kl
fn main() {
    let buf = alloc([]u8, 16);
    let raw = buf as []raw u8;
    print(raw.len, "\n");
}
```
```text output
16
```
```text warning
warning: `buf` is dropped here, freeing the memory a raw pointer was made from
note: the raw pointer is made here
help: if anything still uses that pointer after this (C code, a structure of raw pointers), keep the memory alive with `forget(buf)`; if nothing does, say so with `drop(buf)` before this point
```

Here nothing uses `raw` afterwards, so the warning is only a hint. When
something does (a global holds the pointer, C keeps it), say that the
memory is not to be given back, with **`forget(x)`**: it takes any owner by
move and does nothing with it, so it is never dropped (Rust's
`mem::forget`). Whatever holds the raw pointer is then the one to give it
back, in `unsafe`:

```kl flags="--leak-check"
struct Slot { data: *raw u8, len: i64 }

var KEPT: Slot = Slot { data: null, len: 0 };

fn keep(buf: box []u8) {
    KEPT = Slot { data: &buf[0] as *raw u8, len: buf.len };
    forget(buf);                 // KEPT points at it, so it must stay alive
}

fn release() {
    unsafe { free(KEPT.data); }
    KEPT = Slot { data: null, len: 0 };
}

fn main() {
    keep(alloc([]u8, 8));
    print(KEPT.len, "\n");
    release();
}
```
```text output
8
```
```text stderr
leak check: 0 allocations outstanding (1 allocated, 1 freed)
```

The warning has two quick fixes in the editor ("insert `forget(buf);`" and
"insert `drop(buf);`", chapter 22). It follows a raw pointer by how it is
made: from the owner, a view of it, a view variable given one (or a view a
function returned of it), or a function that returns a raw pointer made so
from its argument. A pointer passed around some other way (stored and read
back, copied) isn't followed, so the warning is a lint, and a checked build
is what finds the use of freed memory. A raw pointer kept from a temporary (`let p =
format("abc")[..] as []raw u8;`) is a warning too: the temporary is dropped
at the end of the statement. Made straight from the temporary owner
(`format("abc") as []raw u8`, `alloc(T) as *raw T`), the raw pointer takes
the memory: it isn't dropped, and giving it back is the program's (`drop(p
as box []u8)`, in `unsafe`).

The reverse conversion, `r as box T`, makes an owner, which is dropped at
its scope's end like any other: it means "this memory is Kl's now". So a
copy of an owner read through a raw pointer, which doesn't own its memory,
must be given to `forget`. And **memory C allocated must never become a Kl
owner**: dropping it would give it to Kl's `free`, which doesn't know it (a
checked build panics, "free of memory that was not allocated"). Keep it raw
and give it back with `c.free` (chapter 16).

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
`c.str` is one (chapter 16).
## What is left to run time

The compiler doesn't check that memory goes back to the heap: it makes it
go back, by dropping owners, and what it can't see is left to run time.
That is leaks, null pointers and indexes out of range (checked in every
build: they panic), and `unsafe` code (a checked build).

### The leak checker

`klc run --leak-check` (also `klc build --leak-check`) counts every heap block
allocated and freed, and reports at exit on stderr. A program that drops
everything it owns reports nothing outstanding. What it still finds:

- a value given to `forget`, which is never dropped;
- what a shallow `free` left behind: `free(b)` of a `box` holding a struct
  gives back the box's block, not the Strings inside the struct, and
  `free(xs)` of a `[dyn]String` gives back the array, not the Strings;
- what top-level variables hold at exit (they are never dropped);
- whatever is alive when the program ends with a panic or `os.exit`;
- memory behind raw pointers, and owners that point at each other (a cycle
  through boxes: nothing can drop it first);
- files that were opened and not `close`d (chapter 14).

```kl flags="--leak-check"
struct Entry { key: String, tags: [dyn]String }

var LAST: String = [];

fn main() {
    var e = Entry { key: format("a"), tags: [] };
    append(&e.tags, format("b"));
    free(e.tags);                 // shallow: the String "b" inside leaks
    LAST = format("kept");        // a top-level variable is never dropped
    let t = format("gone");
    forget(t);                    // given up without being dropped
    print("done\n");
}                                 // e.key is dropped here
```
```text output
done
```
```text stderr
leak check: 3 allocations outstanding (5 allocated, 2 freed)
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
program exits with 101. A panic of an automatic drop says what was being
dropped: `double free (dropping `b`)`. A checked build catches:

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
- It also reports a **live all-zero value** of a type with a `Drop` at its
  automatic drop, where the `Drop` is skipped (chapter 11): ``klc checked:
  a live `Indent` is all zero (dropping `_a`) at f.kl:12:1, so its `drop`
  doesn't run``.

Use it for tests and while developing, as with `--leak-check`. An owner
made from a raw pointer is dropped like any other, so this program has two
owners of one block, and its second drop is a double free:

```kl flags="--checked" exit=101
fn main() {
    let a = alloc(i64);
    let r = a as *raw i64;
    let _b = unsafe { r as box i64 };    // _b owns it too
    print("two owners\n");
}
```
```text output
two owners
```
```text warning
warning: `a` is dropped here, freeing the memory a raw pointer was made from
```
```text stderr
double free (dropping `a`)
```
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
is freed by the code that knows the type), but it doesn't have to: a `T` it
hasn't moved is dropped at its scope's end, as any owner is, and each
instance drops what its type needs. `pick<String>` drops the String it
doesn't return, and `pick<i64>` has no code for it at all:

```kl flags="--leak-check"
fn pick<T>(a: T, b: T, first: bool) -> T {
    if first { a } else { b }
}

fn main() {
    print(pick(format("x"), format("y"), false), "\n");
    print(pick(1, 2, true), "\n");
}
```
```text output
y
1
```
```text stderr
leak check: 0 allocations outstanding (2 allocated, 2 freed)
```

`drop(x)` of a `T` releases it earlier, and nothing in the instance for an
integer.

## Programs from before automatic drop

Before owners were dropped automatically, a program gave back its memory
with `free` (or leaked it). Most such programs compile as they are and do
the same: a `free` or `drop` moves the owner, so the automatic drop then
finds nothing to do, and what was leaked is now given back. But a few
things they could do are errors now, because the drop at the end of a
scope would free or run something while it is still in use. Rust refuses
each of them too, where it has the construct. Each with the change to
make:

- **A view that outlives what it views**: `kept = s[..];` inside a block
  (or a loop body) whose `s` is used after it ends. Error: "`s` is dropped
  here, at the end of its block, while a view of it is in use". Declare `s`
  in the block where the view is used, or keep a copy (`clone(s)`) instead
  of the view.
- **A view of a `match`, `if let` or `while let` binding kept after its
  arm**: `Some(s) => { kept = s[..]; }` of a value matched by value. Error:
  "... at the end of its `match` arm ...". Keep the value in a variable
  and match it through a view (`let p = &opt; match *p { Some(s) => ...
  }`: `s` is then a view of the String in `opt`, "Matching owners" above),
  or keep a copy.
- **A view of a temporary kept past its statement**: through a call (`let
  w = first_word(format(...));`), assigned to a `var` view (`v =
  format(...)[..];`, or `v = if c { format(...) } else { "-" };`), or of a
  method's temporary receiver (`let n = make().name();`). Error: "this temporary (a `String`) is dropped at the
  end of the statement while a view of it is in use" (for the receiver:
  "the temporary receiver of `W.name` is dropped here ..."). Keep the value
  in a variable, `let s = format(...);`, and take the view of that. (A
  `let` that takes the view directly, `let w: str = format(...);`, keeps
  the temporary: lifetime extension, above.)
- **A `defer` that reads a view of a variable declared after it**: `defer
  print(v); let s = format(...); v = s;`. The `defer` runs after `s` is
  dropped (deferred statements and drops run in the reverse order they
  were written, at a `return` as at the block's end). Error: "`s` is
  dropped here, at the end of its block, while a view of it is in use".
  Declare `s` before the `defer`, or keep a copy.
- **A part moved out of a value whose type has a `Drop`**: `let n =
  g.name;`. Error: "cannot move `g.name` out of `g`: `Log` has a `Drop`
  ..." (Rust's E0509). `take(&g.name)` or `swap` it: the `Drop` then sees
  the empty value.
- **A view of a top-level variable's heap memory in use across a drop that
  runs a `Drop`** (a scope's end where a value with a `Drop` is dropped):
  "a view of `LOG`, a top-level variable that owns memory, is in use across
  the `impl Drop for Guard` that dropping `g` runs here". Take the view
  after the drop, or use an index.
- **An interrupt or `every` handler whose drop frees memory**: a local that
  owns memory left to the end of its scope, or an assignment that replaces
  an owner (`B = take(&A);` of two String globals drops `B`'s old value).
  Error: "the `every` handler drops the old value here, which this
  assignment replaces (a `String`), and that frees memory" (or "drops `s`
  at the end of its block"). Move the value somewhere that lives on
  (`swap(&A, &B);` in place of `B = take(&A);` frees nothing: it leaves
  `B`'s old value in `A`, for code outside the handler to drop), `forget`
  it, or do the work outside the handler (chapter 19).

Four more change without an error:

- **A raw pointer to an owner that is then dropped**: before, the owner
  stayed (leaked) and the pointer kept working; now the owner is dropped at
  its scope's end and the pointer is left pointing at freed memory. klc
  warns at the drop ("`buf` is dropped here, freeing the memory a raw
  pointer was made from"): `forget(buf);` if the pointer is still used.
- **A second owner made through a raw pointer** (`r as box T`, or a copy of
  an owner read with `unsafe { *r }`), while the first owner is still
  there: both are dropped now, which frees the memory twice (a checked
  build panics: "double free (dropping `b`)"). `forget` one of them.
- **A store through a view made from a raw pointer to memory that holds
  no value** (C's `malloc`, recycled): `let v = r as *Node; v.name = s;`
  now drops the old `name`, which is garbage there. klc warns where the
  view is made ("a writable view made from a raw pointer ..."): store
  through the raw pointer instead (`(*r).name = s` drops nothing).
- **A value with a `Drop` that was never dropped** now runs its `drop` at
  its scope's end (or at once, for a statement `x;`), which is what
  automatic drop is for: a program whose `Drop` prints shows it.

## Programs from before generic traits

A view a function returns views something inside what its view parameter
views, and klc can't tell which part. So the view a call returns borrows
*all* of what the call was given, as in Rust: while it is in use, nothing
else may write, move or (if the view is writable) read any part of that
value. And `swap` of a place and a view a call made borrows the whole owner
too. Before generic traits, klc took a field after the call (`&v.at(0).x`)
for the same field of the argument (`v.a`, the first field of `v`), so it
accepted some programs that touched another field while the view was in
use. A few of those were wrong (growing `v.a` while the view was held made
it point at freed memory); most were harmless, and accepted only because
the field happened to be another one. All of them are refused now, as Rust
refuses them. Each with the change to make:

- **Another field written or read while the view is in use**: `let p =
  &v.at(0).x; v.c += 1; *p = *p + 1;`. Error: "cannot assign to `v.c`
  while a view of `v` is in use" (or "cannot use `v.c` while a writable
  view of `v` is in use"). Do the other access first, then make the view
  (`v.c += 1; let p = &v.at(0).x;`), or make the view again after it.
- **A call given the view and another part**: `both(&v.at(0).x, &v.c)`.
  Error: "this call gets two views of `v`, and may write through one of
  them". Copy the other part into a local first (`var c = v.c;
  both(&v.at(0).x, &c); v.c = c;`).
- **`swap` with a view a call made**: `swap(&v.a[0].x, v.cm())`. Error:
  "`swap` gets two writable views of `v`". Swap through a local: `var t =
  v.a[0].x; swap(&t, v.cm()); v.a[0].x = t;`.

Messages about such views name the whole value (`v`) where they named a
field before.

## Programs from before the tuple rule

Before the tuple rule (milestone TH), a tuple's elements weren't checked
against each other, so a tuple could hold a writable view and another
view of the same place, and whatever got the tuple could write through one
while it read through the other: a use after free when the write replaced
a String the other element viewed. Such programs are refused now, as Rust
refuses them. Each with the change to make:

- **Two views of one place in a tuple literal**: `report((s, n))` with `s`
  a `str` of `*n`, `(p, &p.x)`, `(get_mut(a, 0), a)`, `(x, x)` with `x`
  writable. Error: "this tuple holds two views of `*n`, and one of them is
  writable". Put one view in the tuple and make the other from it where it
  is used, or put a copy of the value instead of a view.
- **An element given a view of what another element views**: `var t =
  ("none", n); t.0 = s;` with `s` a `str` of `*n`. Error: "this gives the
  tuple `t` two views of `*n`, and one of them is writable". The same
  changes.

## The rules in brief

For code without `unsafe`, the compiler guarantees:

- no use of an owner after it moved or was freed, and no double free;
- every owner is given back at the end of its scope, unless it was moved,
  freed, dropped or given to `forget`;
- no view that outlives what it views: a local, a function's frame, the
  elements of an array that grew, memory that was freed, dropped or
  replaced;
- no write through a view while another view of the same place is in use,
  and no read of a place while a writable view of it is.

Left to run time: leaks of what was forgotten or can't be dropped
(`--leak-check`), null and bounds (every build), and `unsafe` code
(`--checked`, which catches its use after free, double free, stale views and
dead frames, except a pointer into a returned frame once a later call's frame
has covered that memory again). Interrupt handlers can't use the heap at
all, for a reason chapter 19 explains, and a drop that frees memory is
refused there too.

## Exercises

1. Write a function `range(n: i64) -> [dyn]i64` that returns `0..n` in a
   `[dyn]` array. Who drops it, and where? Run with `--leak-check` and check
   that you get 0 outstanding.
2. Build a `String` of the first ten squares separated by commas, and print
   it. *(Hint: separate by appending `", "` before every element except the
   first.)*
3. At the end of the linked list's `main`, write `free(head);`. Run with
   `--leak-check` and explain why the nodes after the first are outstanding.
   Then write `drop(head);` instead.
4. Write `fn longest(words: [dyn]String) -> str`. What does the compiler
   say? Change it to take `words: *const [dyn]String`, and explain why
   that works.
5. Make the arena list's `push_back` keep a `*Node` to the old tail across
   the `append`. Read the error, and say what could go wrong at run time if
   it were allowed.
6. In the `Noisy` example, add a `defer` between two of the `let`s and
   predict the output before you run it.
