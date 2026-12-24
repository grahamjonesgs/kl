# 16. Calling C

Kl programs can call C, and C can call Kl. That opens the C library (glibc
on the PC, musl on the board's Linux, picolibc on bare metal) and any C
you have written: give klc the C files next to the program and it compiles
and links them with the same toolchain. C can't follow Kl's rules, so a
call of C is `unsafe`, and only values C understands cross: integers,
`bool`, C-like enums, pointers and structs of those.

## A first call

`strlen` is in every C library. Declare it with `extern fn`, without a
body, and call it inside `unsafe`:

```kl targets=x86,linux,baremetal
use c;

extern fn strlen(s: *const u8) -> u64;

fn main() {
    let s = c.string("hello, C");
    let n = unsafe { strlen(c.ptr(s)) };
    print("strlen says ", n, "\n");
}
```
```text output
strlen says 8
```

A Kl `str` is a pointer and a length; a C string is a pointer to bytes
that end at a NUL byte. `c.string(s)` (from klc's library `c`, below) makes
an owned copy with the NUL, and `c.ptr` gives the pointer to its first byte.
The copy is a `box []u8`, so it is dropped like any owner, at the end of its
scope. (With `use c;`, `c` is the module's name in that file, so no local can
be called `c`.)

`extern fn name(params) -> R;` declares a C function: Kl calls it with C's
calling convention, under its plain C name (`strlen` here). Every call needs
`unsafe`, because the compiler can't see what C does with the pointers it
is given; without it:

```kl fail
extern fn abs(x: i32) -> i32;

fn main() {
    print(abs(-3), "\n");
}
```
```text error
error: calling the C function `abs` needs an `unsafe` block
note: it is declared `extern fn` here
```

## Your own C

C files go on klc's command line after the program, for `klc build` and
`klc run` alike:

```
klc build main.kl helpers.c                # then ./main
klc run main.kl helpers.c util.c -l m      # -l NAME links a library (libm here)
```

klc compiles each C file with the target's C compiler (the same clang and
C library it links with: see "Where it runs" below) at the program's `-O`
level, with `-g` too under `-g`, and links them in. In this guide, a block
marked as a C file is a file next to the program after it:

```c file=gcd.c
#include <stdint.h>

/* The greatest common divisor, Euclid's way. */
int64_t gcd(int64_t a, int64_t b)
{
	while (b != 0) {
		int64_t t = a % b;
		a = b;
		b = t;
	}
	return a;
}
```

```kl targets=x86,linux,baremetal
extern fn gcd(a: i64, b: i64) -> i64;

fn main() {
    print(unsafe { gcd(1071, 462) }, "\n");
}
```
```text output
21
```

## C calling Kl: `export fn`

`export fn` makes a Kl function C can call by its plain name. Here the C
library's `qsort` sorts an array with a comparison written in Kl: a C file
passes the `export fn` to `qsort`.

```c file=sort.c
#include <stdint.h>
#include <stdlib.h>

/* Written in Kl (export fn). */
int32_t by_last_digit(const int64_t *a, const int64_t *b);

static int compare(const void *a, const void *b)
{
	return by_last_digit(a, b);
}

void sort_by_last_digit(int64_t *xs, int64_t n)
{
	qsort(xs, (size_t)n, sizeof *xs, compare);
}
```

```kl targets=x86,linux,baremetal
extern fn sort_by_last_digit(xs: *i64, n: i64);

/// For qsort, through sort.c: negative, zero or positive.
export fn by_last_digit(a: *const i64, b: *const i64) -> i32 {
    let x = *a % 10;
    let y = *b % 10;
    if x < y { -1 } else if x > y { 1 } else { 0 }
}

fn main() {
    var xs = [53, 21, 99, 40, 17];
    unsafe { sort_by_last_digit(&xs[0], xs.len); }
    for x in xs {
        print(x, " ");
    }
    print("\n");
}
```
```text output
40 21 53 17 99 
```

An `export fn` is an ordinary Kl function too: Kl code calls it as usual,
and it can be a function value. klc adds a small C function of that name
that C calls, which passes the arguments on in Kl's own convention. C
should call `export fn`s only while the program runs, from within a C
function Kl called (as here), and only from the program's own thread. An
`export fn` can't take the name of a C library function klc's runtime
calls (`malloc`, `write`, `memcpy`, ...): the runtime's calls would reach
it. Nor can an `export fn` (or an `extern fn`) be generic: C calls one
function by one name. Export a wrapper for each type instead,
`export fn largest_i64(xs: *const i64, n: u64) -> i64 { ... largest.<i64>(...) }`.
Likewise an instance of a generic type (`Wrap<i64>`) has no C name, so it
can't cross to C, in a signature, a struct C sees or a C global: declare a
non-generic struct with the same fields (`struct WrapI64 { x: i64, y: i64
}`), which C sees by its name. A raw pointer to an instance is opaque to C
(`void *`).

A trait's method can't cross either: a trait holds no `extern fn` or
`export fn` (`export fn` in a trait is a syntax error), and C knows
nothing of the `impl` that a call would pick. Export a wrapper that calls
the method on a type:

```kl
trait Shape {
    fn area(self) -> i64;
}

struct Sq { side: i64 }

impl Shape for Sq {
    fn area(self) -> i64 { self.side * self.side }
}

export fn square_area(s: *const Sq) -> i64 {
    s.area()
}

fn main() {}
```

## What crosses

| Kl | C | |
|---|---|---|
| `i8` .. `i64`, `u8` .. `u64` | `int8_t` .. `int64_t`, `uint8_t` .. `uint64_t` | |
| `f64` | `double` | 8 bytes; on the PC in an `xmm` register, on KlaussCPU (no FPU) its bits in a general register |
| `bool` | `bool` (`_Bool`) | one byte, 0 or 1 |
| a C-like enum (`enum E: u8 { ... }`) | its tag's integer type | `i64` without `: T` |
| `*T`, `*const T` | `T *`, `const T *` | T must cross too |
| `*raw T` | `T *` or `void *` | any T: C sees an opaque pointer |
| a struct of those | the struct with the same fields | by value or by pointer |
| `[N]T` in a struct | `T name[N]` | |
| a union (`union U { ... }`) | the union with the same fields | by value or by pointer; below |
| a bitfield (`name: u8 bits 3`) | `uint8_t name : 3;` | in a struct or union; below |
| `()` (no result, or `-> ()`) | `void` | only as the result: no parameter is a `()` |
| `!` (`-> !`) | `void`, for a `noreturn` function | `extern fn abort() -> !;` |

A Kl struct has **C's layout**: its fields are in the order written, each
at its natural alignment, with the same padding C puts in, so
`struct Mixed { a: u8, b: i64, c: i16 }` and the C struct with the same
fields have the same size (24) and offsets (0, 8, 16) on every target.
That is a promise of the language, and the tests check it against clang on
all three targets. Structs pass by value both ways, as C passes them on
each target: in registers when they are small, else in memory:

```c file=geometry.c
#include <stdint.h>

struct Point { int32_t x, y; };
struct Rect { struct Point lo, hi; uint8_t layer; };

int64_t area(struct Rect b)
{
	return (int64_t)(b.hi.x - b.lo.x) * (b.hi.y - b.lo.y);
}

struct Point centre(const struct Rect *b)
{
	struct Point c = { (b->lo.x + b->hi.x) / 2, (b->lo.y + b->hi.y) / 2 };
	return c;
}

void grow(struct Rect *b, int32_t by)
{
	b->lo.x -= by, b->lo.y -= by, b->hi.x += by, b->hi.y += by;
}
```

```kl targets=x86,linux,baremetal
struct Point { x: i32, y: i32 }
struct Rect { lo: Point, hi: Point, layer: u8 }

extern fn area(r: Rect) -> i64;
extern fn centre(r: *const Rect) -> Point;
extern fn grow(r: *Rect, by: i32);

fn main() {
    var r = Rect { lo: Point { x: 0, y: 0 }, hi: Point { x: 4, y: 6 }, layer: 1 };
    unsafe {
        print(area(r), "\n");
        grow(&r, 1);
        let mid = centre(&r);
        print(area(r), " ", mid.x, ",", mid.y, "\n");
    }
}
```
```text output
24
48 2,3
```

What can't cross is an error that says what to use instead:

```kl fail
extern fn takes_text(s: str);
extern fn takes_items(xs: []i64);
extern fn takes_list(xs: [dyn]i64);
extern fn takes_fn(f: fn(i64) -> i64);

fn main() {}
```
```text error
the extern fn `takes_text` can't pass str (parameter `s`) to or from C: a str has no C type
= help: for a C string use `*const u8`
the extern fn `takes_items` can't pass []i64 (parameter `xs`) to or from C: a slice ([]i64) has no C type
pass a pointer to the first element and the length (`p: *const i64, n: u64`, called with `&xs[0], xs.len as u64`)
an owner ([dyn]i64) can't cross to C: C doesn't follow Kl's ownership
C can call a Kl function declared `export fn` by its name
```

The others: `String` (pass a C string), `box T` (pass a view of what it
holds, `*T`), tagged unions (use a C-like enum or a struct), `Option` and
`Result` (pass a value and a flag, or a raw pointer that is null for
`None`; return an error code and the value through a pointer), tuples
(declare a struct with the same fields, or pass the values one by one),
arrays by value (pass a pointer), trait objects (`box dyn Tr`, `*dyn Tr`:
C has no vtables; pass a function value and a context pointer), and
structs that hold any of these.

### Packed and aligned structs

`#[repr(packed)]`, `#[repr(packed(N))]` and `#[repr(align(N))]` (chapter
17) give a struct the layout of C's `__attribute__((packed))`, `#pragma
pack(N)` and `_Alignas(N)`, checked against clang's `sizeof`, `_Alignof`
and `offsetof` on every target. Such a struct
crosses through a pointer (C's calling conventions treat packed and
over-aligned structs by value specially, and klc doesn't follow that):

```c file=hdr.c
#include <stdint.h>

struct __attribute__((packed)) hdr { uint8_t kind; uint32_t len; };

uint32_t hdr_len(const struct hdr *h) { return h->len; }
void hdr_set(struct hdr *h, uint32_t n) { h->kind = 2; h->len = n; }
```
```kl
#[repr(C, packed)]
struct Hdr {
    kind: u8,
    len: u32,
}

extern fn hdr_len(h: *const Hdr) -> u32;
extern fn hdr_set(h: *Hdr, n: u32);

fn main() {
    var h = Hdr { kind: 1, len: 70000 };
    print(size_of(Hdr), " ", unsafe { hdr_len(&h) }, "\n");
    unsafe { hdr_set(&h, 5); }
    print(h.kind, " ", h.len, "\n");
}
```
```text output
5 70000
2 5
```

An address crosses as a `u64`: `p as u64` from a pointer, `a as *raw T` back
(the address of a buffer, for C or for a device's register).

### Unions

A C union is declared with Rust's word for it: `union Name { ... }`, the
fields as a struct's. They all start at offset 0, so the union is as big as
its largest field (rounded up to its alignment, the largest field's), and
writing one field overwrites the others' bytes. A union holds plain data,
as C's does: integers, `f64`, `bool`, C-like enums, raw pointers, and
arrays, structs and unions of those (no owners, views, strings, `Option`s
or function values).

- A union literal names **exactly one field**: `Num { f: 1.5 }`. The bytes
  that field doesn't cover are zero.
- **Writing** a field is safe: `n.i = 3;`. **Reading** one is `unsafe`
  (Rust's rule): the bytes may be another field's, so which field holds a
  value is the program's to know. Pointing to a field, `&n.i`, is `unsafe`
  too.
- A union has no `==` (which field would it compare?), and no patterns of
  its fields; it prints as `Num { .. }`. It is copied, passed and returned
  as any plain value, and `size_of`, `align_of` and `offset_of` (0 for every
  field) work.
- A union crosses to C **by value** as well as through pointers, as clang
  passes it on each target (on the PC a union of `f64`s alone goes in an
  `xmm` register, one mixing an `f64` with integers in an integer register);
  `#[repr(C)]` changes nothing, and `#[repr(packed)]` or `#[repr(align(N))]`
  unions cross through pointers only, as such structs do.

C structs often have **anonymous** unions (`union { int n; double d; };`
inside a struct, its fields named as the struct's own). Kl has no anonymous
members: declare the union and give the field a name, `body: Body`, and
write `p.body.n` where C writes `p.n` (the layout is the same):

```c file=packet.c
#include <stdint.h>

struct packet {
	uint8_t kind;
	union { int32_t n; double d; uint8_t bytes[8]; };
};

void fill(struct packet *p, int which)
{
	p->kind = (uint8_t)which;
	if (which == 1)
		p->n = -5;
	else
		p->d = 2.5;
}

union num { int64_t i; double f; };

union num half(union num x) { x.f /= 2; return x; }
```
```kl targets=x86,linux,baremetal
union Body { n: i32, d: f64, bytes: [8]u8 }

struct Packet {
    kind: u8,
    body: Body,
}

union Num { i: i64, f: f64 }

extern fn fill(p: *Packet, which: i32);
extern fn half(x: Num) -> Num;

fn main() {
    var p = Packet { kind: 0, body: Body { n: 0 } };
    unsafe {
        fill(&p, 1);
        print(p.kind, " ", p.body.n, "\n");
        fill(&p, 2);
        print(p.kind, " ", p.body.d, " ", p.body.bytes[7], "\n");
    }
    var x = Num { f: 3.0 };
    print(size_of(Packet), " ", offset_of(Packet, body), " ", x, "\n");
    x = unsafe { half(x) };
    print(unsafe { x.f }, " ", unsafe { x.i }, "\n");
    x.i = 1;                        // writing a field: safe
}
```
```text output
1 -5
2 2.5 64
16 8 Num { .. }
1.5 4609434218613702656
```

Reading a field outside `unsafe` is an error:

```kl fail
union Num { i: i64, f: f64 }

fn main() {
    let x = Num { f: 1.0 };
    print(x.i);
}
```
```text error
using the field `i` of the union `Num` needs an `unsafe` block
```

### Bitfields

A C struct's bitfields (`unsigned mode : 3;`) are fields written with their
width: **`name: T bits N`**, where T is C's declared type (an integer type,
whose size is the storage unit and whose signedness is the field's; or
`bool`, C's `_Bool`) and N from 1 to T's bits. An unnamed bitfield, C's
`unsigned : 4;`, is `_: u32 bits 4`: padding that takes room; and C's
zero-width one, `unsigned : 0;`, is `_: u32 bits 0`, which moves the next
field to the start of the next `u32` unit. The fields are laid out as clang
lays them out on every target (the System V rules: a bitfield goes in the
current unit of its type if it fits there, else at the next one; an
ordinary field after it at the next byte, aligned as usual), checked
against clang's.

- `s.mode` reads the bits as a T (a signed field sign-extended); `s.mode =
  v` writes them, leaving the other fields' bits alone. A value too wide
  for the field is cut to its bits, as in C (`as` cuts the same way); a
  literal that doesn't fit is an error.
- A bitfield has no address: `&s.mode` and `offset_of(T, mode)` are errors,
  and patterns can't name one (`..` passes over it). Otherwise it is a
  field: struct literals, `+=`, `==`, printing, lldb and the language server
  see it, and a bitfield struct crosses to C by value or by pointer.
- A `#[repr(packed)]` struct can't have bitfields (C compilers pack them
  with rules of their own). A union may have them (each at bit 0).

```c file=flags.c
#include <stdbool.h>
#include <stdint.h>

struct flags {
	bool ready : 1;
	uint8_t mode : 3;
	int8_t level : 4;
	uint32_t count : 20;
	uint32_t : 0;
	uint16_t tail;
};

int check(const struct flags *f)
{
	return f->ready && f->mode == 5 && f->level == -3 && f->count == 1000 && f->tail == 7;
}

struct flags next(struct flags f) { f.mode++; f.count *= 2; return f; }
```
```kl targets=x86,linux,baremetal
struct Flags {
    ready: bool bits 1,
    mode: u8 bits 3,
    level: i8 bits 4,
    count: u32 bits 20,
    _: u32 bits 0,
    tail: u16,
}

extern fn check(f: *const Flags) -> i32;
extern fn next(f: Flags) -> Flags;

fn main() {
    var f = Flags { ready: true, mode: 5, level: -3, count: 1000, tail: 7 };
    print(size_of(Flags), " ", unsafe { check(&f) }, "\n");
    f = unsafe { next(f) };
    print(f, "\n");
    let wide: u8 = 13;
    f.mode = wide;                  // 13 is 0b1101: 3 bits keep 0b101
    f.level -= 6;                   // -3 - 6 = -9 wraps to 7 in 4 bits
    print(f.mode, " ", f.level, "\n");
}
```
```text output
8 1
Flags { ready: true, mode: 6, level: -3, count: 2000, tail: 7 }
5 7
```

The header `klc build --lib` writes declares a union as `union U { ... };`
and a bitfield as `uint8_t mode : 3;`.

## Pointers, and memory C owns

A `*T` or `*const T` parameter is a view, with the same rules as for a Kl
function (chapter 6): the argument is borrowed for the call, two views of
one place where one is writable are an error, and a view result follows
the one-input rule, so the compiler takes it to point into the one view
argument. That suits a C function like `strchr`. A pointer C owns (from
`malloc`, a static buffer, `getenv`) is better declared a **raw pointer**,
`*raw T`, which the compiler doesn't track. Struct fields that hold
pointers are raw too, since a view can't be stored.

A raw pointer is followed inside `unsafe`. Two things make C's memory easy
to use there:

- `p[a..b]` of a `*raw T` is a raw slice, `[]raw T`, of the elements from
  `p`'s `a`-th to before its `b`-th: C's pointer and length as a Kl slice,
  bounds-checked from then on. It needs the end (`p[..n]`), checks only
  that `a <= b`, and panics on a null `p` unless it is empty.
- `p as *raw U` makes a raw pointer of another type from one (C's
  `void *`), and is safe, as making any raw pointer is.

Memory C allocated goes back to C: `c.free(p)` is C's `free` (Kl's own
`free` takes only what `alloc` made), and `c.malloc(n)` is C's `malloc`.
Keep it a raw pointer, and **never turn it into a Kl owner**
(`(c.malloc(n) as *raw T) as box T`, in `unsafe`): a Kl owner is dropped
at its scope's end, which gives the memory to Kl's `free`, and that isn't
C's.

```kl targets=x86,linux,baremetal
use c;

extern fn strdup(s: *const u8) -> *raw u8;

fn main() {
    let name = c.string("kl");
    unsafe {
        let copy = strdup(c.ptr(name));       // C's memory
        let bytes = copy[..2];                // []raw u8, two bytes
        bytes[0] = 'K';
        print(c.str(copy as *const u8), "\n");
        c.free(copy);

        let squares = c.malloc(4 * 8) as *raw i64;
        let xs = squares[..4];
        for i in 0..4 {
            xs[i] = i * i;
        }
        print(xs[3], "\n");
        c.free(squares as *raw u8);
    }
}
```
```text output
Kl
9
```

A Kl value can live in C's memory too: `*r = v` stores it, through a raw
pointer `r`. A store through a raw pointer (`*r = v`, `(*r).f = v`,
`xs[i] = v` of a `[]raw T`) doesn't drop what was there before, as
Rust's `ptr::write`: memory from `malloc` holds no value, only bytes. The
value stored is the program's from then on: take it out (`take(&*r)`,
which leaves the empty value) to drop it, before the memory goes back to
C. To replace a value that is there, take the old one out first:
`take(&*r);` alone drops it at the `;` (else the old value leaks, at any
depth: `(*r).b.name = v` drops nothing either). A view made from the raw
pointer (`r as *T`, `&*r`, a `var self` method called on `*r`) is
different: its assignments drop the old value, as any view's, so the
memory must already hold a valid value there, and klc warns where a
writable view of a type that owns something is made from a raw pointer.
Write C's memory through the raw pointer first.

```kl targets=x86,linux,baremetal flags="--leak-check"
use c;

struct Entry {
    id: i64,
    name: String,
}

fn main() {
    unsafe {
        let e = c.malloc(size_of(Entry)) as *raw Entry;
        *e = Entry { id: 1, name: format("first") };   // nothing dropped
        print((*e).id, " ", (*e).name, "\n");
        take(&(*e).name);                              // the old name dropped
        (*e).name = format("second");
        print((*e).id, " ", (*e).name, "\n");
        take(&*e);                                     // the Entry dropped
        c.free(e as *raw u8);
    }
}
```
```text output
1 first
1 second
```
```text stderr
leak check: 0 allocations outstanding
```

## C strings: `use c;`

klc's library `c` (lib/c.kl) has what C strings need:

| | |
|---|---|
| `c.string(s: str) -> box []u8` | an owned copy of `s` with a NUL after it, dropped at its scope's end. A NUL inside `s` ends the string as C sees it |
| `c.ptr(b: []const u8) -> *const u8` | the first byte, for a `const char *` parameter (it panics unless `b` ends in a NUL) |
| `unsafe fn c.str(p: *const u8) -> str` | the C string at `p` as a str, its length found by `strlen`: a view of what `p` views, valid while C keeps it there (`append` it to a String to keep it). Unsafe: you make sure there is a NUL there, and `p` isn't null |
| `c.str_in(b: []const u8) -> str` | the C string in bytes Kl holds (a buffer C filled): up to the first NUL in `b`, or all of `b`. Safe: it never reads past `b` |
| `c.malloc(n: u64) -> *raw u8`, `c.free(p: *raw u8)` | C's heap |

`c.str` is an **`unsafe fn`**: a function only `unsafe` code may call,
because it relies on its caller for something the compiler can't check
(here, that strlen finds a NUL before the end of the memory `p` points
into; chapter 6 has `unsafe fn`). For a string C fills into a Kl buffer,
`c.str_in(buf[..])` is the safe form. For a pointer C owns, declare it
`*raw u8` and view it in `unsafe`, where keeping it valid is up to you:

```kl
use c;

extern fn getenv(name: *const u8) -> *raw u8;

fn main() {
    let key = c.string("KL_GUIDE_NO_SUCH_VARIABLE");
    let v = unsafe { getenv(c.ptr(key)) };
    if v == null {
        print("not set\n");
    } else {
        print(unsafe { c.str(v as *const u8) }, "\n");
    }
}
```
```text output
not set
```

## C functions with `...`: `printf`

A C function with a variable number of arguments (`printf`, `snprintf`, a
logging function of your own) is declared with `...` after its named
parameters, as in C and Rust, and called with any number of values after
them:

```c file=vsum.c
#include <stdarg.h>

/* The sum of n doubles. */
double vsum(int n, ...)
{
	va_list ap;
	va_start(ap, n);
	double s = 0;
	for (int i = 0; i < n; i++)
		s += va_arg(ap, double);
	va_end(ap);
	return s;
}
```

```kl targets=x86,linux,baremetal
use c;

extern fn printf(fmt: *const u8, ...) -> i32;
extern fn snprintf(buf: *raw u8, n: u64, fmt: *const u8, ...) -> i32;
extern fn vsum(n: i32, ...) -> f64;

fn main() {
    let small: u8 = 200;
    let big: i64 = 5000000000;
    print("from Kl\n");
    unsafe {
        printf(c.ptr("%d %u %ld %.2f %s\n\0"), -7, small, big, 2.5, c.ptr("C\0"));
    }
    var buf: [16]u8 = [0; 16];
    let n = unsafe { snprintf(&buf[0] as *raw u8, 16, c.ptr("<%d>\0"), 42) };
    print(c.str_in(buf[..]), " ", n, "\n");
    print(unsafe { vsum(3, 1.5, 2.0, 0.25) }, "\n");
}
```
```text output
from Kl
-7 200 5000000000 2.50 C
<42> 4
3.75
```

The values after the named parameters get C's *default argument
promotions*, so the C function's `va_arg` finds what it expects:

| Kl value | what C receives |
|---|---|
| `bool`, `i8`, `i16` | an `int`, sign-extended (a bool is 0 or 1) |
| `u8`, `u16` | an `int`, zero-extended (as C promotes `unsigned char`) |
| `i32`, `u32`, `i64`, `u64` | as they are: `int`, `unsigned`, `long`, `unsigned long` |
| `f64` | a `double` |
| `*T`, `*const T`, `*raw T`, `null` | a pointer (`null` is `NULL`) |
| an integer literal without a type, or an expression of them only (`1 << 4`) | an `int` (an `i32`); one whose value doesn't fit is an error |

The format string must agree with the types, as in C: `%d` reads an
`int`, `%ld` a `long` (an `i64`), `%f` a `double`. An untyped literal is an
`int`, so for `%ld` give it a type, `5 as i64`; a `%ld` that reads an
`int` reads whatever the other half of the register holds. Anything else
(a struct, a tuple, an array, a slice, a `str`, a `String`, an `Option`, an
enum, a function value) is an error saying what to pass instead: a pointer,
a C string (`c.string` and `c.ptr`) for a `%s`, `e as i32` for an enum.

Kl's `print` and C's `printf` write to the same standard output (C's
`stdout`, buffered once), so what each prints comes out in order. One
exception: while `every` handlers run under Linux (chapter 19), Kl writes
straight to the file, unbuffered, and C's `stdout` still buffers, so call
C's `fflush` (`extern fn fflush(f: *raw u8) -> i32;`, `fflush(null)`)
after a `printf` there.

Declaring a well-known variadic function (`printf`, `scanf`, `open`,
`ioctl`, ...) without `...` is an error, since a call through a fixed
parameter list isn't a call of `...` (on x86-64 the `f64`s go astray).
Kl itself can't define one: `...` on an `export fn` or a Kl function is an
error (take a slice instead).

## C's global variables: `extern let` and `extern var`

A variable C defines is declared at the top level with `extern var` (or
`extern let`, when Kl only reads it), with its type and without a value:
its name is C's symbol, as an `extern fn`'s is.

```c file=config.c
#include <stdint.h>

int32_t verbosity = 2;
const char *app_name = "demo";
double ratios[3] = {0.5, 0.25, 0.125};

int32_t c_verbosity(void)
{
	return verbosity;
}
```

```kl targets=x86,linux,baremetal
use c;

extern var verbosity: i32;
extern let app_name: *raw u8;
extern var ratios: [3]f64;
extern fn c_verbosity() -> i32;

fn main() {
    unsafe {
        print(c.str(app_name as *const u8), " ", verbosity, " ", ratios, "\n");
        verbosity = 5;                 // C sees it
        ratios[0] *= 4.0;
        let p = &verbosity;            // a *i32 to C's variable
        *p += 1;
        print(c_verbosity(), " ", ratios[0], "\n");
    }
}
```
```text output
demo 2 [0.5, 0.25, 0.125]
6 2
```

Every read, write and `&` of a C global is `unsafe`, as a Rust `extern
static` is: C may change it at any time, from code the compiler can't see,
and a pointer to it may be anywhere. An `extern let` can't be written (`&`
gives a `*const T`). Its type is plain data C can hold: integers, `bool`,
`f64`, C-like enums, raw pointers (`*raw T`: a view can't be stored, and
C's `const char *` is a `*raw u8`), and structs and arrays of those; not a
`str`, a slice, an owner, an `Option` or a tuple. A C global isn't a
constant: it can't give a top-level variable its value or an array its
length. `pub extern var` in a module is used qualified (`m.counter`); its C
name is still `counter`, and the same C global may be declared in several
modules with the same type.

A C global's reads and writes are ordinary loads and stores, not volatile
(as a Rust `extern static`'s): the compiler may keep a value it read in a
register while nothing it can see changes the variable. So a loop like
`while flag == 0 {}` may never see C's signal handler set `flag`. In a
`wait until`'s condition the C globals it reads are read afresh on every
test (volatile loads), since waiting for something asynchronous is what
`wait until` is for:

```kl fragment
extern var flag: i32;

fn main() {
    unsafe {
        wait until flag == 1;          // C's signal handler sets it
    }
}
```

Elsewhere, read such a variable through a raw pointer as hardware
registers are read, or with an atomic `load` (`(&flag).load()`, chapter
19).

Thread-local C variables (`errno`, which is a macro over a function in
the C libraries) can't be declared: `errno` is an error with a hint; call
C's `__errno_location()` instead, or Kl's `os` library. With `-g`, the
debugger shows a C global from C's own debug information (`p verbosity`).

## What `unsafe` covers, and what is still checked

Calling C is `unsafe` because C can do anything with what it is given: keep
a pointer past the call, write past the end of a buffer, free Kl's memory.
Those are yours to get right, as with raw pointers. Everything around the
call is still checked as for a Kl call:

- a view argument is borrowed for the call, so the owner can't be freed
  or grown meanwhile, and a writable view can't share its place with
  another argument;
- a view result is tied to the view argument (the one-input rule), so it
  can't outlive it;
- C can call back into Kl (any `export fn`), so a view of a top-level
  variable that owns memory can't be held across a call of C, as across a
  call of a Kl function.

- C can call back into Kl, so a call of C counts as a call of every
  `export fn` for the rules of interrupt and `every` handlers (chapter
  19): a handler that calls C can't reach an export that uses the heap,
  and a top-level variable an export uses must be `shared` if a handler
  uses it too.
- An `extern fn` whose result is a writable view (`*T`) must take its view
  argument writable too: `extern fn strchr(s: *const u8, ch: i32) -> *u8`
  is an error (declare the result `*const u8`, or `*raw u8`).

The other direction needs care too. A raw pointer to a Kl owner (`buf as
[]raw u8`, `&buf[0] as *raw u8`) that C keeps past the call doesn't keep the
owner alive: `buf` is dropped at its scope's end, and C is left with freed
memory. klc warns where that drop is ("`buf` is dropped here, freeing the
memory a raw pointer was made from"). Memory that C keeps a raw pointer to
is given up with `forget(buf);`, and then it is yours to give back when C
is done (a raw `free` in `unsafe`), or `drop(buf)` before that point if
nothing keeps it. A view given to C, for the length of the call, needs
none of this.

```kl fragment
extern fn register_buffer(p: *raw u8, n: u64);

fn start() {
    let buf = alloc([]u8, 256);
    unsafe { register_buffer(&buf[0] as *raw u8, 256); }
    forget(buf);                 // C keeps the pointer: don't give it back
}
```

In return, C must keep to Kl's side of the deal: a `*T` it gets is valid
only during the call, two `*T` parameters of an `export fn` must not
overlap where one is written, an `export fn`'s `*T` arguments must not
point into memory a Kl top-level owner owns (the export could grow or
free it), and memory goes back to whoever allocated it.

## Checked builds

A checked build (`--checked`, chapter 6) checks every access through a
pointer against Kl's own heap and stack. Memory klc didn't allocate (C's
heap, C's static data, a string C returns) is **foreign**: accesses to it
aren't checked, since the build doesn't know where C's blocks begin and
end. Two things are still caught: an access to a dead stack frame (C's
frames included: a pointer to a local of a C function that returned), and
a pointer C hands back into Kl's heap, which is checked as always (a use
after free, say). Kl's `free` of C's memory panics in a checked build,
since only `alloc`'s blocks may be freed with it; C's code itself is never
checked.

## C calling a Kl library: `klc build --lib`

A Kl file without `fn main` can be a library for a C program, as Rust's
`staticlib`: `klc build --lib stats.kl` writes the static library
`libstats.a` (the file's code and its modules', Kl's runtime, and any C
files given) and the C header `stats.h` beside it, with a prototype for
each `export fn` and the structs they take. A module's struct has the
module's name in front (`geo.shapes.Rect` is `struct geo_shapes_Rect`), and
two structs that would get one C name are an error. The C program includes
the header and links the library:

```
klc build --lib stats.kl                    # libstats.a and stats.h
clang app.c libstats.a -lm -o app           # the board: klausscpu-clang ... -static
```

```c file=app.c
#include <stdio.h>
#include "kl.h"

int main(void)
{
	double xs[] = {2, 4, 9};
	struct Bounds r = stats_range(xs, 3);
	printf("C: %.1f..%.1f, mean %.2f\n", r.lo, r.hi, mean(xs, 3));
	printf("C: %ld values seen\n", (long)seen());
	return 0;
}
```

```kl c-main=app.c
var count: i64 = 0;

struct Bounds {
    lo: f64,
    hi: f64,
}

/// The smallest and the largest of the n values at xs.
export fn stats_range(xs: *const f64, n: i32) -> Bounds {
    let v = unsafe { (xs as *raw f64)[..n as i64] };
    var r = Bounds { lo: f64.INFINITY, hi: f64.NEG_INFINITY };
    unsafe {
        for x in v {
            r.lo = r.lo.min(x);
            r.hi = r.hi.max(x);
        }
    }
    count += n as i64;
    r
}

export fn mean(xs: *const f64, n: i32) -> f64 {
    var sum = 0.0;
    unsafe {
        for x in (xs as *raw f64)[..n as i64] {
            sum += x;
        }
    }
    print("Kl: summing ", n, " values\n");
    sum / n as f64
}

export fn seen() -> i64 {
    count
}
```
```text output
Kl: summing 3 values
C: 2.0..9.0, mean 5.00
C: 3 values seen
```

(The guide's tests build this library as `libkl.a` with the header `kl.h`.)
The header gives the C types of the exports: `int8_t` .. `uint64_t`,
`bool`, `double`, pointers (`const` for a `*const T`, on the level it
qualifies: `*const *raw u8` is `char *const *`; a pointer to `u8` is
`char *`), a C-like enum as its tag's integer, and each struct an `export
fn` uses (a module's `shapes.Square` is `struct shapes_Square`; a
`#[repr(packed(N))]` one in `#pragma pack(N)`, N at most 16, which is the
natural layout of anything larger). It works from C++ too: its
declarations are in an `extern "C"` block, a function that never returns
is `KL_NORETURN` (`[[noreturn]]` in C++, `_Noreturn` in C), and a name
that is a C or C++ keyword gets a `_` (a field `new` is `new_`).

klc writes the header only over a header it wrote before (the first line
says so): if `NAME.h` is there and is yours, a C helper's own header beside
`NAME.kl` and `NAME.c`, the build stops with an error, and `-o
DIR/libNAME.a` (or another name) puts the library and its header
elsewhere.

The library sets Kl's runtime up itself, before C's `main` runs (a
constructor), so the C program needs no call to start it: Kl's top-level
variables keep their values between calls, the heap works, `print` writes
to C's `stdout` (in order with `printf`), and a `--checked` or
`--leak-check` library reports when the program exits. A panic ends the C
program as it ends a Kl program (the message, then exit status 101).
What a library doesn't have:

- `fn main` (an error: the C program has its own) and `every` or
  interrupt handlers (an error: the C program owns the timer and signals);
- the program's arguments: `os.args()` is empty (C's `main` has them);
- bare metal: `--lib` is for the targets with an operating system, since
  a bare-metal C program starts in crt0, which runs no constructors and
  halts when `main` returns;
- `klc run` and `klc test`: a library doesn't run on its own;
- two Kl libraries in one C program: each holds Kl's runtime, so their
  symbols clash. Put both in one library (modules).

`export fn`s must be called on the C program's main thread, one call at a
time, as when Kl calls C and C calls back.

## Where it runs

| Target | C compiler and C library |
|---|---|
| `x86_64-linux` | the PC's `clang` (`KLC_CLANG`) and its C library (glibc) |
| `arm64-macos`, on a Mac | Apple's `clang` (`KLC_CLANG`) and macOS's C library |
| `klausscpu-linux` from the PC | klausscpu-runtime's `klausscpu-clang` wrapper and the board's sysroot (musl), linked static |
| `klausscpu-linux` on the board | the board's own clang (/opt/llvm) and C library |
| `klausscpu-none` | klausscpu-llvm's clang with picolibc's headers; `-l NAME` takes picolibc's libraries (libm), or the kit's on the board |

The same program and C files build for all of them; `--emit-ll` writes the
IR alone and doesn't compile the C files. In VS Code, the setting
`kl.buildArgs` (`["helpers.c", "-l", "m"]`) adds the C files and libraries
to every build (chapter 22). With `-g`, lldb steps from Kl into C and back
and shows both in a backtrace; an `export fn` shows as its Kl function and
the C function klc made for it.

## Not there yet

- Anonymous unions and structs inside a struct: name the field (above).
- Bitfields of a `#[repr(packed)]` struct, or of a C-like enum type.
- C's thread-local variables (`errno`, `_Thread_local`): declare a C
  function that returns the variable's address.
- C calling Kl through function values: C calls Kl only by an `export
  fn`'s name (C can take its address, as `sort.c` does above).
- A descriptor out of an `os.File`, or an `os.File` made from a C one: the
  file's fields are `os`'s own, and nothing gives them out or takes them. A
  program that gets a descriptor from C (`pipe`, `socket`) reads, writes and
  closes it with C's functions, and can give it to `child.poll`; an opened
  `os.File` can go to neither.
