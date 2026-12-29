# Kl

**New to Kl? Start with [Kl in an afternoon](docs/guide/short.md), then the [user guide](docs/guide/README.md).** This README is the
reference for what is implemented, milestone by milestone.

Kl (a working name) is a small compiled language with Rust-like syntax for
programming KlaussCPU, first under Linux on the board, later bare metal. Its
compiler, `klc`, is written in Kl itself (klk/, SELF_HOSTING_PLAN.md) and
emits LLVM IR text; clang (the KlaussCPU fork of LLVM for the board, the
host clang for x86_64) turns that into an executable linked with a small C
runtime. It is built from a committed seed with no Rust (`bootstrap/build.sh`,
below). The first klc, in Rust, was retired at h2: the git tag `seed-1` names
the commit seed 1 was built from, and its last state is h2's parent, 2a5f6ba.

The design and the milestones are in [KL_LANGUAGE_PLAN.md](KL_LANGUAGE_PLAN.md);
what is still open is in [OPEN_ITEMS.md](OPEN_ITEMS.md), what was done in [OPEN_ITEMS_HISTORY.md](OPEN_ITEMS_HISTORY.md).
This README describes what is implemented: milestones **K1**, the core
language; **K2**, memory: pointers, the heap, `defer`, and growable
arrays and strings; **K3**, function values, enums and `match`;
**K4**, the board's hardware: devices, registers and bit fields, under
Linux and bare metal; and **K5**, interrupts: top-level and `shared`
variables, `interrupt` handlers (bare metal), `every N ms` (everywhere)
and `critical`. Since then: `wait change`, waiting for a register to
change with a timeout (under Linux the kernel waits), **K6**: klc
running on the board itself, and four gaps in the language closed (see
"Equality, constants and loop control" below): `==` on strings, arrays,
structs and enums; array lengths and top-level constants built from
constants; `break` with a value, `..=` and labelled loops. And read-only
views, `*const T` and `[]const T` ("Read-only views" below): `let` data
can't be written through any direct path; checked builds, `klc --checked`
("Checked builds" under Memory), which catch use after free, double and
bad frees, stale views of grown arrays and dead stack frames at run time;
and milestone **D**, ownership and borrowing ("Ownership and borrowing"
below): owners (`box T`, `box []T`, `[dyn]T`, String) move, views (`*T`,
`[]T`, `str`) borrow and can't be stored, and the compiler rejects use
after move or free, double frees, dangling views and views invalidated by
growth, with `unsafe` and raw pointers as the escape hatch. And the
tooling: debug information (`klc build -g`, "Debug information" below), a
language server (`klc lsp`; with rename, signature help and quick fixes
since milestone **L**) and a VS Code extension that edits, builds,
runs and debugs Kl programs ("Editor support"). And milestone **M**,
modules ("Modules" below): one file is one module, `pub` items,
`module.name` and `use module.{a, b}`, with klc's libraries as modules.
And milestone **F**, C interop ("C interop (F)" below): `extern fn` calls
C, `export fn` lets C call Kl, structs have C's layout and pass by the
target's C ABI, `klc build main.kl helpers.c -l m` compiles and links C,
and the library `c` has C strings. And milestone **R**, methods ("Methods
(R)" below): `impl Point { ... }` gives a struct or enum associated
functions (`Point.new(1, 2)`) and methods (`p.len()`), whose receiver
`self`, `var self` or `self: Self` is lent or moved as an explicit
argument would be. And milestone **O**, `Option` and `Result` ("Option and
Result (O)" below). And milestone **S**, the `os` module ("The os module
(S)" below): arguments, the environment, exit status, standard input and
error, files and time for programs under Linux, `fn main() ->
Result<(), E>`, and the unit type `()`. And milestone **P**, printing and
testing ("Printing any value, assert and tests (P)" below): `print`,
`os.eprint` and `format` take any value (`Point { x: 1, y: 2 }`, `[1, 2]`,
`Some("a")`); `assert`, `assert_eq` and `assert_ne`; `test fn` and `klc
test FILE.kl`, which runs each test in a process of its own. And
milestone **H**, hardware ("Hardware (H)" below): `size_of`, `align_of`
and `offset_of`, `#[repr(packed)]` and `#[repr(align(N))]` structs,
`#[align(N)]` and `#[link_section]` on variables; atomic operations on
`shared` integers and through pointers; the CPU's own instructions as
intrinsics (`use cpu;`); and a mock whose UART, timer and cache behave
as the board's. And milestone **N**, floating point ("Floating point
(N)" below): `f64`, software floating point on KlaussCPU, with Rust's
literals, operators, `as`, methods and constants, printed and parsed
exactly on every target. And milestone **A**, automatic drop ("Automatic drop
(A)" below): owners are dropped where their scope ends, as in Rust (RAII);
`free`, `drop` and `defer` release memory earlier, and `forget` gives an
owner up without dropping it.

```
struct Point { x: i32, y: i32 }

fn add(a: Point, b: Point) -> Point { Point { x: a.x + b.x, y: a.y + b.y } }

fn sum(xs: []const i64) -> i64 {          // reads only
    var total: i64 = 0;
    for x in xs { total += x; }
    return total;
}

fn main() {
    let p = add(Point { x: 1, y: 2 }, Point { x: 3, y: 4 });
    print("p = ", p, "\n");               // p = Point { x: 4, y: 6 }
    let nums = [1, 2, 3, 4];                // [4]i64
    print("sum = ", sum(nums[..]), "\n");

    var names: [dyn]str = [];               // growable, on the heap
    append(&names, "ada", "bob");
    var s: String = [];
    append(&s, names.len, " names, first ", names[0]);
    print(s, "\n");
    assert_eq(names[..], ["ada", "bob"]);
}                                           // s and names are dropped here

test fn adds() {                            // `klc test` runs it
    assert_eq(add(Point { x: 1, y: 1 }, Point { x: 2, y: 3 }), Point { x: 3, y: 4 });
}
```

## Building and running

```
bootstrap/build.sh                   # build/klc and build/klc-tools, from the seed (about 6 minutes)

build/klc run prog.kl                # build for this machine and run
build/klc build prog.kl -o prog --target x86_64-linux
build/klc build prog.kl -o prog                   # for the board's Linux (the default, on a Mac too)
build/klc build prog.kl -o prog.elf --target klausscpu-none   # bare metal
build/klc build prog.kl --emit-ll -o -            # print the LLVM IR
build/klc run prog.kl helpers.c -l m              # with C files and a library (F)
build/klc build --lib lib.kl -o liblib.a          # a static library and lib.h for a C program (Q2)
build/klc test prog.kl                            # run its `test fn`s, each on its own (P)
build/klc fmt prog.kl                             # format it in place (Z; --check, --diff, --stdin)
build/klc doc prog.kl -o docs                     # reference pages from doc comments (G; --lib, --private)
build/klc test --doc prog.kl                      # run the doc comments' examples (G; --doc --lib)
build/klc gen-board ../klaussCPU/MMIO_MAP.md lib/board.overrides > lib/board.kl
```

**The Kl klc** (SH6h, SELF_HOSTING_PLAN §76). `bootstrap/build.sh` needs xz
(or python3's lzma), python3 and the host clang, no Rust: it builds the compiler of the committed
seed (`bootstrap/klc-seed.bc.xz`, LLVM bitcode of an earlier klc at each
hosted target, with `bootstrap/SEED`), which builds this tree's compiler (klk/main.kl),
which builds itself; the two must give the same IR at each target (the
fixed point), and the second is installed as `build/klc`, with the tools
(`fmt`, `doc`, `lsp`, `gen-board`, `test --doc`: klk/tools.kl) as
`build/klc-tools` beside it. `klc fmt|doc|lsp|gen-board` and `klc test
--doc` run klc-tools from klc's own directory, so keep the two together.
Both embed the libraries and the runtime (klk/libtext.kl, made by
klk/tools/libpin.py from lib/ and runtime/klrt.c): after changing either,
run `klk/tools/libpin.py` and build again. Until then build/klc has the
old library: the test suite, `klk/tools/gates.sh` and the VS Code extension's log
warn when build/BUILD-INFO names other sources than the tree's. A klc in `<repo>/build/` finds
the checkouts beside the repository by its own path (klausscpu-runtime,
klausscpu-llvm/build/bin, klausscc, below); one anywhere else uses the
environment variables (`KLC_KLAUSSCPU_RUNTIME`, `KLAUSSCPU_LLVM_BIN`) and,
on the board, the board's defaults. So link klc rather than copy it
(`ln -s $PWD/build/klc ~/bin/klc` works: klc finds klc-tools and the
checkouts through the link's target); a copy needs klc-tools beside it and
those variables.

- **The seeds**: bootstrap/ holds seed 3 (RS3, SELF_HOSTING_PLAN §161: klk with `pub` fields); an older one is
  in git at the next seed's source commit (the tags `seed-1`, `seed-2`, `seed-3` name each seed's).
  `bootstrap/build.sh --verify-seed` checks the chain in one command: seed 1 rebuilt by the Rust klc of its
  commit (built by cargo at the tag), each later seed by the one before it, and the newest by itself; each
  must be the committed module at each target it has, as one LLVM's llvm-dis shows the two (so a newer LLVM than
  the seed's still verifies it; SEED records the exact llvm-as builds, rustc and the klausscpu-llvm commit).
  `bootstrap/reseed.sh --with build/klc` makes a new seed when the compiler's source wants a
  language feature the seed's compiler lacks (one merge adds the feature,
  the next re-seeds and may use it).
- **The Rust klc** was retired at h2: the tag `seed-1` (f921a91, seed 1's source commit) keeps it, its last
  state is h2's parent 2a5f6ba. `--verify-seed` builds it at the tag, or takes `--rust-klc KLC` (cargo's, in
  a checkout of the tag; a Kl klc is refused). Pulling h2 into an older checkout: "Editor support", the end.

Testing, the merge gate and the stored answers: "Tests" below. Building klc needs no Rust, but running the full checks (`klk/tools/gates.sh`, whose `suite` gate is tests/suite.rs) also needs a Rust toolchain with cargo.

Options: `--target x86_64-linux|klausscpu-linux|arm64-macos|klausscpu-none` (default
`klausscpu-linux`), `-o OUT` (default: the input's name without `.kl`, or
`.ll` with `--emit-ll`), `--emit-ll` (write IR instead of an executable),
`-O0`..`-O3` (clang's level, default `-O2`, or `-O0` with `-g`), `-g`
(debug information: DWARF for lldb and gdb; see "Debug information"
below), `--leak-check` and
`--checked` (see Memory below), `--mmio linux|mock` (how a hosted program reaches device
registers; see Hardware below), C files (`FILE.c`, compiled and linked
with the program) and `-l NAME` (link libNAME; see "C interop (F)"),
`--lib` (`klc build` only: a static library and C header for a C program,
from a file without `main`; "Quick wins 2" below). `klc run` builds for the machine klc runs
on (x86_64 on the PC, the board's Linux on the board, arm64-macos on a Mac) and exits with the
program's status.

Toolchains (on the PC; klc on the board is below):
- **x86_64-linux**: `clang` from `PATH` (`KLC_CLANG` overrides).
- **klausscpu-linux**: klausscpu-runtime's `linux/rustc/klausscpu-clang`
  wrapper, found next to this repository
  (`../klausscpu-runtime/linux/rustc/klausscpu-clang`; `KLC_KLAUSSCPU_CLANG`
  overrides). It adds `--target=klausscpu-unknown-linux-musl` and the board's
  sysroot; klc links statically (`-static`).
- **klausscpu-none** (bare metal): klausscpu-llvm's `build/bin` clang and
  ld.lld (`../klausscpu-llvm/build/bin`; `KLAUSSCPU_LLVM_BIN` overrides) and
  a klausscpu-runtime checkout with `picolibc-install`
  (`../klausscpu-runtime`; `KLC_KLAUSSCPU_RUNTIME` overrides). See
  "Bare metal" below.
- **`klc build --lib`** (Q2) archives with klausscpu-llvm's `llvm-ar`
  (`KLC_AR` overrides; else `ar` from `PATH`).

The runtime (`runtime/klrt.c`) and the libraries (`lib/*.kl`) are compiled
into klc (klk/libtext.kl), which builds the runtime with every program, so
klc works from any directory.

## The language

### Core (K1)

**Types.**
- Integers `i8 i16 i32 i64 u8 u16 u32 u64`, and `bool` (and since milestone
  N `f64`: "Floating point (N)" below).
- `str`: a read-only byte slice (pointer + length). Literals live in rodata.
- `[N]T`: a fixed array, a value. N is a constant expression (`[16]u8`,
  `[SIZE * 2]u8`; below).
- `[]T`: a slice (pointer + length), a view of elements stored elsewhere.
  `[]const T` is a read-only one (below).
- Structs with named fields: `struct P { x: i32, y: i32 }`. Value semantics:
  `let`, assignment, arguments and results copy them.
- Arrays and structs nest freely; a struct can't contain itself.

**Literals.**
- Integers: `1_000`, `0xFF`, `0b1010`, `0o17`. A literal takes the type the
  context expects (`let x: u8 = 200;`, `x + 1`, an argument, a field), and
  is i64 otherwise. Out-of-range literals are errors.
- `'A'` is a u8. Escapes in characters and strings: `\n \t \r \0 \\ \' \"
  \xNN`.
- `"text"` is a str (strings may span lines).
- Arrays: `[1, 2, 3]` and `[0; 64]` (64 zeros).
- Structs: `Point { x: 1, y: 2 }` (every field once, in any order).

**Expressions and operators** (precedence as in Rust):
- arithmetic `+ - * / %`, comparisons `== != < <= > >=` (not chainable;
  `==` and `!=` compare any two values of one type, by content: below),
  `&& || !`, bitwise `& | ^ !`, shifts `<< >>`, and `as`;
- unary `-` (signed integers only); `!` is logical on bool and bitwise on
  integers; `& | ^` also work on bools, without short-circuiting.

**Integer semantics.**
- No implicit conversions: both operands of an operator have the same type.
  A shift's amount may be any integer type.
- `as` converts between integer types (truncating, sign- or
  zero-extending), and from bool to an integer.
- Arithmetic wraps. Division and remainder by zero panic. `MIN / -1` wraps
  to `MIN`, and `MIN % -1` is 0.
- A shift amount is taken modulo the bit width (`x << 65` is `x << 1` for
  an i64). `>>` is arithmetic for signed types and logical for unsigned.

**Indexing and slicing.**
- `a[i]` on arrays, slices and str, with any integer index type. It is
  bounds-checked; a negative index is out of bounds.
- `a[i..j]`, `a[i..]`, `a[..j]` and `a[..]` make a slice (a str from a
  str), checked so that `0 <= i <= j <= len`; `a[i..=j]` and `a[..=j]`
  include `j` (checked so that `j < len` and `i <= j + 1`).
- `x.len` is the length (i64) of an array, slice or str.
- A failed check calls the runtime's panic: `panic at FILE:LINE:COL: index
  out of bounds: the len is 3 but the index is 7` on stderr, exit status
  101.

**Statements.**
- `let x = e;` declares an immutable variable, `var x: T = e;` a mutable
  one (a type is optional for both; an initial value is required).
  Shadowing is allowed.
- Assignment `=` and `+= -= *= /= %= &= |= ^= <<= >>=` to variables,
  fields and elements. The place must be writable: rooted in a `var`, or
  reached through a `*T` or `[]T` (whatever variable holds the view: `let`
  only fixes which elements a slice views), or an element of a writable
  `[dyn]T` or String. `let` data, and anything reached through a
  `*const T` or `[]const T`, is read-only ("Read-only views" below).
  Elements of a str can't be written.
- `if c { } else if d { } else { }` is also an expression:
  `let m = if a > b { a } else { b };`.
- Blocks are expressions: their value is their last expression without
  `;`.
- `while c { }`, `loop { }`, `for i in a..b { }` or `a..=b` (the variable
  has the bounds' type; the bounds are evaluated once), and `for x in xs { }`
  over an array, slice or str. Any of them may have a label, `'outer:`, for
  `break 'outer` and `continue 'outer`; `break VALUE` gives a `loop` its
  value (below). `x` is a copy of each element; a loop over an
  array runs over a copy of it, so the body may change the array.
- `break`, `continue`, `return [e]`. These, and `loop` without `break`,
  never complete, so they fit where any value is expected
  (`let x = if ok { 1 } else { return; };`); code after them is never
  run, but it is still checked.
- A block-like expression (`if`, `while`, `{ }`, ...) followed by more
  statements needs no `;`, but then it must not produce a value.
- Assignment evaluates the value first, then the place, as in Rust.

**Functions.**
- `fn name(a: T, b: U) -> R { ... }`, recursion, and items in any order.
- A function's value is its body's last expression, or `return`.
- Parameters are immutable.
- `main` takes no parameters and returns nothing or `i32` (the exit
  status).

**`print(a, b, ...)`.** A built-in taking any number of values, printed
with no separators: integers, bools (`true`/`false`), strs and Strings as
they are, and (since milestone P) any other value as it is written in Kl:
`Point { x: 1, y: 2 }`, `[1, 2, 3]`, C-like enums (K3) by the variant's
name, tagged unions as `Shape.Circle(5)`, `Some(3)`; see "Printing any
value, assert and tests (P)".

**Slices are views.** A slice doesn't keep its storage alive. (Until
milestone D a slice of a local array returned from its function pointed
into a dead stack frame, and a slice of a temporary reused in a loop saw
the next value; since D both are compile errors: "Ownership and borrowing"
below.) A slice of a `let` array is a `[]const T`, which can't write it.

### Memory (K2)

There is no garbage collector. Memory was managed by hand, with `defer`
to keep it tidy, until milestone A: now an owner is dropped, and its memory
given back, where its scope ends ("Automatic drop (A)" below), and `free`,
`drop` and `defer` are ways to release it earlier. (Milestone D added
ownership and borrowing rules, which the compiler checks: "Ownership and
borrowing" below. This section says how things work; that one what the
compiler allows.)

**Pointers.**
- `*T` is a pointer to a T. `&place` takes the address of a variable, a
  field or an element (`&x`, `&p.pos`, `&arr[i]`).
  - `&` of a writable place is a `*T`; of read-only data (a `let`, or
    through a `*const T` or `[]const T`) a `*const T`, which can only read.
  - The address of a temporary (`&f()`, `&5`) is an error.
- `*p` reads or writes the target. `p.field`, `p[i]` and `p[a..b]` look
  through a pointer to a struct, array, slice, `[dyn]T` or String (one
  level).
- `null` is the null pointer; its type comes from the context
  (`var p: *i64 = null;`, `p == null`). Pointers of the same type
  compare with `==` and `!=`; there is no pointer arithmetic.
- Every dereference is checked: dereferencing null panics with
  `null pointer dereference` and the position.
- Pointers are views: parameters, locals and temporaries only (D). A
  struct may refer to itself through `box Self` or `[dyn]Self`.

**The heap.**
- `alloc(T)` returns a `box T`, the owner of a zeroed T on the heap.
  `alloc([]T, n)` returns a `box []T` of n zeroed elements (n of any
  integer type). Both are pointers in the generated code (a `box []T` a
  slice header).
- Zero means 0, false, null, empty slices and strs, and empty `[dyn]T` and
  String, so every type has a valid zero value.
- An owner is dropped, and its memory given back, where its scope ends
  (A). `free(x)` frees one early: a `box T`, a `box []T`, a `[dyn]T` or a
  String, shallowly; `free` of null (or of an empty `[dyn]`) does nothing. Freeing a
  view is an error; freeing twice and using freed memory are compile
  errors in safe code (D), and caught by a checked build (`--checked`,
  "Checked builds" below) in `unsafe` code.
- Running out of memory panics (`out of memory`), as does a negative
  length.

**`defer stmt;`** runs `stmt` when the enclosing block is left, last
deferred first:
- at the end of the block;
- on `return`, after the return value has been computed;
- on `break` and `continue` out of the block.

A block's value is also taken before its deferred statements run. Panics
don't run deferred statements (the process exits). The statement is an
expression, an assignment or a block; it runs with the variables' values
at exit time, and it can't `return` or `break`/`continue` out of itself.

```
let buf = alloc([]u8, 4096);
defer free(buf);        // frees it when the block ends; buf's own drop then finds it moved
```

**Growable arrays `[dyn]T`.**
- A `[dyn]T` is a handle `{ data, len, cap }` to elements on the heap.
  - `[]` is the empty one, with no allocation:
    `var xs: [dyn]i64 = [];`.
  - The element type can be anything but a view, including structs,
    boxes and other `[dyn]` arrays.
- `append(&xs, a, b, ...)` adds elements; it takes a pointer, so a function
  can append to a caller's array (`fn fill(xs: *[dyn]i64)`). The capacity
  starts at 4 and doubles. Since milestone E, `[dyn]T` has Rust's `Vec`
  methods too (`push`, `pop`, `insert`, ...: "Collect, the vector and
  `rev` (E)" below).
- `xs.len` and `xs.cap` are i64. `xs[i]` is bounds-checked against `len`
  and can be assigned. `xs[a..b]` is a `[]T` slice. `for x in xs` visits
  the elements present when the loop starts; the loop views `xs`, so the
  body can't append to it (D: loop over the indexes for that).
- `free(xs)` frees the elements early (an array is dropped at its scope's end).
- `append` evaluates all its values, in order, before it appends any.
  They may come from the array itself (`append(&a, a[0])`). (A String
  appended to itself is a compile error since D: `append(&s, s)` lends `s`
  twice; append a `clone`.)
- **Growing moves the elements.** An `append` that grows the array would
  leave anything still pointing at the old elements dangling: slices of
  it (`a[..]`, and strs sliced from a String) and pointers to its elements
  (`&a[i]`). Since D the compiler rejects an `append` while such a view is
  in use, and copying a handle moves it.

**String** is the growable string builder: a `[dyn]u8` with string
formatting.
- `var s: String = [];` makes an empty one.
- `append(&s, ...)` takes the same values as `print`: integers (in
  decimal), bools and strs or Strings, and (milestone P) any other value,
  written as `print` writes it.
- `s[..]` or `s[a..b]` is a `str` view. `s[i]` is a byte you can read and
  write. `s.len` and `s.cap` work as for `[dyn]T`.
- `print(s)` prints it; it is dropped at the end of its scope, or `free(s)`
  frees it earlier.

I chose a separate String type over a bare `[dyn]u8` because `append` on a
`[dyn]u8` must add one byte per u8, while a builder should format integers
in decimal. One type can't do both without a second function name.

**`panic(msg)`** (msg a str or String) prints `panic at FILE:LINE:COL:
msg` on stderr and exits with status 101.

**The leak checker.** `klc build --leak-check` (or `klc run
--leak-check`) builds the runtime counting every heap block allocated and
freed. At exit it reports on stderr:
`leak check: 0 allocations outstanding (12 allocated, 12 freed)`. Since A
it finds what is not dropped: a value given to `forget`, what a shallow
`free` left, what top-level variables hold at exit, whatever is alive at a
panic or `os.exit`, memory behind raw pointers, cycles, and open files.

**Checked builds.** `klc build --checked` (or `klc run --checked`) makes
a run-time checking build (2026-11-22; implies `--leak-check`); the
program is unchanged. It panics (`panic at FILE:LINE:COL: ...`, status
101) on:
- use after free (`use after free`), including the old elements of a
  `[dyn]` array or String that grew (`use after free: the [dyn] array grew
  and moved its elements`, `... the String grew and moved its bytes`):
  slices, `&xs[i]` pointers and copies of the handle from before the move;
- `double free`, `free of memory that was not allocated` (a stack slice, a
  global) and `free of a pointer into the middle of an allocation`;
- `use of a dead stack frame (a pointer or slice outlived the function it
  pointed into)`.

How:
- **Allocator** (runtime/klrt.c, `KL_CHECKED`). Every block is in a table
  of (start, end, state), sorted and searched by bisection. `free` and
  growth never give memory back: the block stays, marked freed or moved,
  and filled with 0xA5, so no address is ever reused. Memory only grows.
  The table changes with interrupts off (SIGALRM blocked hosted), since
  handlers may look things up (they can't allocate).
- **Accesses.** Each load or store through a pointer, slice, `[dyn]`,
  String or str calls `@kl.rt.check(addr, size, sp, loc)`. Its fast path
  passes an address outside [lowest, highest] heap address ever allocated
  and outside the dead stack, or one in a 4096-entry cache of live blocks
  (by 64-byte granule); the rest goes to the runtime. The paths: `*p`
  (read, and as a place), `p.f`/`p[i]` through a pointer (the whole
  pointee, when the pointer is followed), an element of a slice, str,
  `[dyn]` or String (read, write, `&xs[i]`), `for` over a view (each
  element; a `[dyn]`'s handle again each time round when it isn't a
  variable), `==` (inside the comparison functions, which take the
  location), `print` and `panic` of a str or String, `append` (the target's
  handle, the str and String values appended to a String; the runtime
  checks the target's elements before it grows them), a slice's or index's
  header when a bound or index evaluated after it ran code, and `free`
  (`kl_free_at`, which classifies the pointer).
- **Stack.** Stacks grow down on x86_64 and KlaussCPU. Each function reads
  its stack pointer once at entry (`llvm.stacksave`); an address between
  the stack's lowest possible address and that pointer is in a dead frame.
  The lowest: bare metal, klausscpu.ld's `__heap_end` (when the stack
  pointer is in [`__heap_end`, `_stack_top`]); Linux, RLIMIT_STACK (at most
  256 MiB) below `kl_rt_init`'s frame. Kl functions are `noinline` in a
  checked build, so a returned frame is really gone, and an aggregate
  parameter (a struct, array, slice header...) is copied into the
  callee's own frame, so `&s` or a slice of an array parameter dies with
  the call (ordinarily the callee uses the caller's per-call copy). A handler's checks see
  its own stack pointer, below the frames it interrupted.
- Without `--checked` the IR is byte-identical to before (tests/ir.sums,
  for all three targets).
- **Not caught:** an access through a pointer into a returned frame once a
  later call's frame covers that memory again; a temporary array's slot
  reused within one function. Bounds and null were always checked.
- **Cost** on the PC (-O2): a quicksort of a million heap `i64`s 2.2×, a
  300 000-node binary tree 6.3×, a word count over a 1.3 MB String 2.1×.
- Since D, safe code can't make these mistakes, so the tests reach them
  through raw pointers in `unsafe` code.
- Tests: run/checked_* (each error, on x86_64 and the emulator),
  run/checked_every (an `every` handler checking accesses while the main
  program allocates), tests/checked/paths.kl (29 access paths, each on
  freed memory, on x86_64 at -O0 and -O2 and on the emulator), and every
  program of tests/run, tests/hw, examples and the guide again with
  `--checked` (same output; on x86_64 at -O0 and -O2, the emulator at -O2,
  and built for klausscpu-linux). tests/board.sh and
  tests/board-baremetal.sh build a checked variant with `KL_CHECKED=1`.

### Functions and enums (K3)

**Function values.** Functions are values, but they don't capture
anything (closures do: milestone J, below), and there are no nested
functions, so context is passed explicitly (a `*Ctx` parameter, say).
- `fn(A, B) -> R` is a function type; `fn(A)` returns nothing. A `->`
  binds to the innermost `fn`: `fn() -> fn() -> i64` returns a function.
- A top-level function's name, not called, is a value of its function
  type: `let f = double;`. Built-ins (`print`, `free`, ...) aren't values.
- Function values can be stored in variables, struct fields, arrays,
  `[dyn]` arrays and behind pointers, passed, returned, and called:
  `f(x)`, `s.handler(x)`, `table[i](x)`, `choose(n)(x)`, `(*pf)(x)`.
  The callee is evaluated first, then the arguments.
- Types match exactly: same parameter types in order, same result.
- `==` and `!=` compare two function values of the same type (are they
  the same function?).
- **Null.** A function value can be `null` (`var f: fn(i64) = null;`,
  `f == null`). I allowed it because `alloc` zeroes memory and every type
  has a zero value, so a heap struct with a function field starts out
  null anyway; this way programs can test for it. Calling a null function
  value panics: `call of a null function value` at the call's position.

```
fn apply(f: fn(i64) -> i64, v: i64) -> i64 { f(v) }

struct Button { name: str, on_press: fn(*Counter, i64) -> bool }

let table = [double, square, negate];   // [3]fn(i64) -> i64
print(table[i](7), apply(square, 3));
```

**Enums.** One declaration covers both kinds:

```
enum Dir { North, East, South, West }            // C-like
enum Code: i8 { Ok = 0, Warn = 5, Err, Fatal = -128 }
enum Shape { Circle(i64), Rect(i64, i64), Empty } // a tagged union
```
- Variants are written `Dir.North`, `Shape.Circle(5)`, `Shape.Empty`.
  (A local variable named like an enum hides it in expressions, not in
  patterns.) A variant isn't a function value: `Shape.Circle` alone is an
  error.
- A variant may hold values, given by position: `Rect(i64, i64)`. Any
  types work (str, String, pointers, structs, arrays, function values,
  other enums by value). To name the values, hold a struct.
- An enum has a tag of an integer type, i64 unless given after `:`. Each
  variant's tag value is the one after `=`, or the previous one plus one
  (the first is 0). Values must fit the type and be distinct.
- **C-like enums** (no variant holds values) are just the tag. They
  compare with `==` and `!=`, convert to integers with `as`
  (`Dir.East as i64` is 1), and `print` and `append` to a String write
  the variant's name (`East`); `as i64` gives the number. There is no
  conversion from integers to enums.
- **Tagged unions** (some variant holds values) are a tag plus a payload
  area as big and as aligned as the largest variant's values. They are
  values like structs: copied by `let`, assignment and calls. They can't
  be printed; `==` compares the variant and its values.
- An enum may refer to itself through a pointer, slice or `[dyn]`
  (`Bin(Op, *Expr, *Expr)`), not by value.
- The zero value (from `alloc`) has tag 0: the variant with value 0 and
  zeroed values. If no variant has value 0, the zero value is no
  variant: it prints as `<invalid Level>`, and a `match` without a `_`
  arm panics on it (`enum `Level` has no variant with the value 0`).

**`match`** is a statement or an expression:

```
let area = match s {
    Shape.Circle(r) => 3 * r * r,
    Shape.Rect(w, h) if w == h => w * w,
    Shape.Rect(w, h) => w * h,
    Shape.Empty => 0,
};
match n {
    0 => print("zero"),
    1 | 2 | 3 => print("small"),
    x if x < 0 => print("negative ", x),
    _ => {}
}
```
- It works on integers, bools and enums (a pointer needs `*p`); since
  milestone Q also on structs, tuples and strings.
- Patterns:
  - `Enum.Variant`, or `Enum.Variant(a, _, c)` binding each value to a
    new immutable variable or ignoring it with `_`; every value must be
    listed. Since milestone Q patterns nest (`Wrap.In(Shape.Empty)`), below.
  - integer and character literals (`-1`, `'a'`), `true` and `false`;
  - `_`, or a name, which matches anything (a name binds the value). A
    bare variant name (`South =>` for `Dir.South`) is an error, since it
    would silently match everything;
  - `p | q`: alternatives, which can't bind names.
- `pattern if cond =>` adds a guard, checked after the bindings.
- The arms are tried in order. The scrutinee is evaluated once, and its
  tag read once. Bindings are copies, taken when their arm is chosen, so
  assigning to the matched variable in an arm doesn't change them. (When
  a guard could change the scrutinee before a later arm binds from it,
  the match works on a copy of the whole value.)
- Arms are separated by `,`, optional after a block. An arm's body is an
  expression, or an assignment (`Dir.North => n += 1,`). As an
  expression, the arms have one type, like `if`/`else` branches; arms
  that never complete (`return`, `break`, `continue`) fit any type.
- **Exhaustiveness.** Without a `_` or name arm, a match on an enum must
  name every variant and a match on a bool both values; a match on an
  integer always needs one. Arms with a guard don't count. The error
  lists what is missing: `non-exhaustive match: missing variants
  `Shape.Rect`, `Shape.Empty``. A pattern after a catch-all, or one
  matched again (also within one arm's `|` alternatives), is an error
  too.


### Hardware (K4)

A program reaches the board's devices through typed **registers**: `use
board;` declares KlaussCPU's devices (lib/board.kl, generated from
klaussCPU's MMIO_MAP.md), and a program can declare its own with `device`.
The compiler checks every access against the register's declaration, and
the same source runs under Linux on the board, bare metal, and on the PC
against a mock.

```
use board;

/// `n` in binary-coded decimal (each 7-segment digit shows a hex nibble).
fn bcd(n: u32) -> u32 {
    var v = n;
    var out: u32 = 0;
    var shift: u32 = 0;
    while v > 0 {
        out |= (v % 10) << shift;
        v /= 10;
        shift += 4;
    }
    out
}

fn main() {
    let start = Timer.clock_ms;                  // a 64-bit read-only register
    for n in 0..21 {
        Board.leds = Board.switches;             // read one register, write another
        Seg7.all = bcd(n as u32);                // the digits
        Rgb.led1.g = (n % 16) as u8;             // a 4-bit field: read, change, write
        wait until Timer.clock_ms - start >= (n as u64 + 1) * 100;
    }
    Seg7.blank.trigger();                        // any write blanks the display
    print("done\n");
}
```

This builds for the board's Linux (`klc build prog.kl`; run it as root),
bare metal (`--target klausscpu-none`), or the PC (`klc run prog.kl`,
against the mock). The demos in `examples/` are complete programs: the LEDs
following the switches, a 7-segment counter, an RGB colour wheel, and a
UART "hello" written byte by byte.

**Devices and registers.**

```
device Uart at 0xF001_0000 {
    reg tx_data : W  u8 @ 0x00;
    reg rx_data : R  u8 @ 0x08 consuming;
    reg status  : R  u3 @ 0x10 { tx_busy: bit 0, rx_empty: bit 1, rx_full: bit 2 }
}
```
- A device has a base address; each register an offset (`@`). Registers
  are 64-bit doublewords: base and offsets are multiples of 8, and every
  access is one 64-bit load or store of the whole register.
- The **access mode** is `R`, `W` or `RW`, with the register's value type:
  an integer type (`u16`, `i32`...) or `uN` for an N-bit register (`u12`:
  a u16 value of which 12 bits matter). When reads and writes differ, give
  both: the 7-segment display takes packed digits and reads back padded
  ones, `reg all : W u32, R u64 @ 0x10;`. A register without a type has
  only fields, or is a trigger.
- **Attributes**, after the offset:
  - `consuming`: a read has a side effect (it pops a FIFO);
  - `trigger`: any write acts and the value doesn't matter (write-only, no
    type, no fields);
  - `shadowed`: the compiler keeps a copy of the last value written (in
    the program, starting at 0), so a field write needn't read the
    register;
  - `linux`: the board's Linux driver allows it (see Linux below);
  - `waitable`: the driver can wait for it to change (`wait change`,
    below). It must be readable and not `consuming`.
- **A rule**, `when COND` or `when COND keeps`, after the attributes: when the
  register is ready to be written (to be read, if it can't be written). COND is
  made of tests of the same device's readable, not `consuming` registers: a
  one-bit field or its `!`, `REG == N`, `REG.FIELD == N`, `REG & MASK == N`,
  `REG & BIT != 0`, joined by `&&` and `||`. With `keeps` a write doesn't end
  the condition. An access is refused unless on every way to it in its function the
  rule was seen to hold and nothing since may have ended that: a write or `consuming`
  read of a register whose rule tests those bits, a call that may do one, C, `print`
  for the UART, or a handler that may, unless look and access are in one `critical`.
  `Dev.reg.unchecked(v)` and `Dev.reg.unchecked()` are the plain access without that. `reg tx_data : W u8 @ 0x00 when !status.tx_busy;`
- **Fields**, in braces: `name: bit N` (a bool) or `name: bits HI..LO` (the
  smallest unsigned type that holds it), or either with `as E` for a C-like
  enum whose values fit the field (`speed: bits 3..2 as Speed`). Fields
  can't overlap or leave the register's width, and a register read and
  written in different formats can't have them.
- `device type T { reg ...; }` declares registers without an address, and `device D: T at
  A;` a device of the type (`{ interrupt ...; }` may follow). `D` is then a value of the
  type `T`, its 8-byte address: it is `Copy`, has `==`, and goes into parameters,
  structs, arrays and globals; `d.reg` is an access. `T` can have an `impl` and be `pub`. Its
  registers can't be `shadowed`. A ready check (`when`) holds for the device it looked at, known by
  its variable, and an access through any value of the type ends it.
- `device` blocks may appear in any program, not just lib/board.kl. They
  may also declare interrupt sources (K5, below).

**Access.**
- `Dev.reg` reads the register; `Dev.reg.field` reads it and extracts the
  field. Each use is a new read: `Board.switches + Board.switches` reads
  twice.
- `Dev.reg = value;` writes it. `Dev.reg.field = value;` writes a field:
  - on a register that can be read, it **reads the register**, replaces
    the field's bits and writes the whole register back
    (read-modify-write, two accesses);
  - on a `shadowed` register it starts from the copy instead, with no
    read; whole writes update the copy;
  - on a write-only register that isn't shadowed it is an error: the
    hardware can't say what the other bits should be.
- `op=` works on registers and fields (`Board.leds += 1`, `Dev.ctl.on ^=
  true`); it reads (or takes the copy), computes and writes. The value on
  the right is evaluated first, as in every assignment.
- A trigger register is written with `Dev.reg.trigger();` (it writes 0).
- Values are written with only the register's (or field's) width of bits,
  and reads give only those bits. A literal that doesn't fit is an error;
  a run-time value is cut to the width. A bool field also takes the
  literals `0` and `1` (`Timer.mask.timer = 1`).
- `wait until cond;` polls: it evaluates `cond` until it is true
  (`wait until !Uart.status.tx_busy;`). To wait for a register to change,
  with a timeout, use `wait change` (below); for a time to pass, `wait 20 ms;`.
- `wait Dev.reg = value;`, `wait Dev.reg` and `wait Dev.reg within T ms|s [else
  { ... }]` (a read; an `Option` without `else`) wait until the register's rule
  holds, then access it. `value` is worked out first. When the program has
  handlers, the last look and the access are in one `critical`, so no handler
  comes between them. They may be used in a handler and in `critical`.
- A register has no address: `&Dev.reg` is an error.

**Checks.** These are compile errors, each naming the register:
- writing a read-only register or a field of one (also with `op=`);
- reading a write-only register (a trigger is written with `.trigger()`);
- a constant too wide for the field or register (`Rgb.led1.r = 16`: 4
  bits), or out of the value type's range;
- an unknown register or field (the message lists the right ones);
- assigning a whole value of the wrong type (`Board.leds` is u16, so a u8
  needs `as u16`);
- a field write or `op=` on a write-only register that isn't `shadowed`, or
  on a `consuming` one (the read it needs would have the side effect), or
  `op=` on a register whose reads and writes differ;
- `= value` on a trigger, `.trigger()` on anything else;
- mistakes in declarations: misaligned addresses, two registers at one
  offset, a register or mode given twice, bad types, fields out of range or
  overlapping, attributes that contradict the mode;
- under Linux, a register the driver doesn't allow (below).

klc also has **warnings** now: they are shown with the source line, like
errors, but the program is still built. The first is a `consuming` register
read twice in one expression (`Uart.rx_data << 8 | Uart.rx_data`: each read
pops a byte, so the order matters and it is probably a mistake). What
counts is one evaluation: the reads along one way through the expression,
including the value of a nested `{ }` block and the conditions of an
`else if` chain. `if` branches and `match` arms are alternatives, so
`if c { Uart.rx_data } else { Uart.rx_data }` is one read; separate
statements and loop iterations are separate reads.

**`use board;`** brings in lib/board.kl: the LEDs and switches (`Board`;
`Board.switches.sw0` to `sw15` are the single switches),
the 7-segment display (`Seg7`), the RGB LEDs (`Rgb`), the UART (`Uart`),
the timers and interrupt controller (`Timer`: `mask`, `pending`, `vec0`..
`vec3`, `period`, `count`, `clock_ms`, `cpu_features` with its feature
bits), the cache controller (`Cache`), the performance counters (`Perf`),
the TRNG (`Trng`), the blitter (`Blit`) and the AES and GCM blocks (`Aes`,
`Gcm`). Read lib/board.kl for the names. It is generated:

```
klc gen-board ../klaussCPU/MMIO_MAP.md lib/board.overrides > lib/board.kl
```
- The generator reads what is regular in MMIO_MAP.md: each section headed
  `NAME — base `0xADDR``, and its tables with `Offset`, `Reg` (or `Name`)
  and `RW` (or `Access`) columns and, if present, `Width` and `Bits`. A
  register listed once for reads and once for writes (the 7-segment
  registers) gets both. Rows it can't read (offset ranges such as
  `0x010..0x048`, widths such as `64×8`) are left out and listed in the
  output.
- lib/board.overrides says what the tables don't: which sections to
  generate and their device names, name prefixes to strip, and per
  register a name, a type where the table has no width, `consuming`,
  `trigger`, `shadowed`, `linux`, `when COND [keeps]` and fields. Every register it names must
  be in its table, so a change to the map that breaks it is caught. The
  output is compiled before it is printed.
- The suite checks that lib/board.kl is what the generator makes of
  the current map, and that its `linux` registers are exactly the
  driver's whitelist, with the same directions.

**Targets.** Every access is one 64-bit access of the whole register; how
it is made depends on the target.
- **Bare metal** (`--target klausscpu-none`): a `volatile` i64 load or
  store at the register's address, with the masking and shifting for
  fields around it.
- **The board's Linux** (`klausscpu-linux`): user space can't map the
  device registers on KlaussCPU, so each access is a call into the
  runtime, which asks the kernel's /dev/klausscpu-mmio driver (an
  `ioctl`, a few microseconds). The runtime opens the device on first use.
  - The driver is root-only and allows only some registers: the LEDs and
    switches, the 7-segment display, the RGB LEDs, and the read-only
    TIMER_COUNT, CLOCK_MS and CPU_FEATURES. lib/board.kl marks them
    `linux`; using any other register in a klausscpu-linux program is a
    compile error naming it. (A program's own `device` can mark any
    register `linux`; the driver still refuses it at run time, so the
    kernel remains the gate.)
  - A failing access panics with the register's name and address and the
    reason: `can't write Board.leds (0xf0040000): /dev/klausscpu-mmio:
    permission denied (hardware access needs root)`, or that there is no
    driver, or that the driver doesn't allow the register.
- **x86_64** (tests on the PC): the runtime's mock. Registers are a
  register file in memory, all 0 at the start, and every access is logged:
  `write Board.leds @0xf0040000 = 0x5a5a`, `read  Board.switches
  @0xf0040008 -> 0x0`. The log goes to the file `KL_MMIO_LOG` names, or to
  stderr (after `mmio: `). `KL_MMIO_MOCK` takes comma-separated items:
  - `0xf0040008=0x1234` sets a register's initial value;
  - `0xf0040008@3=0x5` changes it: from its fourth read on (after 3
    reads) it reads 0x5. Each sample of a `wait change` is a read, so this
    simulates someone flipping a switch;
  - `wait=enotty` or `wait=eperm` makes the mock's KLMMIO_WAIT fail as an
    older kernel or the driver would, so the runtime's polling is tested;
  - `uart=4b6c` types bytes (two hex digits each) into the UART's RX FIFO
    (milestone H).

  So that time passes, each read of CLOCK_MS adds 1 to it afterwards (a
  `wait change` timeout runs on real time, though). Since milestone H the
  registers programs wait on behave as the board's ("Hardware (H)": the
  timer, the UART, the cache controller), unless `KL_MMIO_MOCK` names
  them. Every register is allowed. A `wait change` is one log line, saying how it
  ended, with the last value: `wait  Board.switches @0xf0040008 mask
  0xffff old 0x1 changed -> 0x9` (or `timeout -> ...`).
- `--mmio linux` or `--mmio mock` picks the backend for a hosted target
  (`--mmio linux` on the PC shows the driver-less error path).

**Bare metal.** `--target klausscpu-none` makes an ELF for the klausscc
emulator (`klausscc -i prog.elf --emulate`) or the board (`klausscc -i
prog.elf -s -m` loads it over the UART). klc links it the way
klausscpu-runtime's baremetal/Makefile links its programs: it compiles
that checkout's `src/crt0.c`, `src/uart_stubs.c`, `src/syscalls.c` and
`src/stdio_handles.c` (and Kl's runtime) for each build, and links them
with picolibc's `libc.a` and `klausscpu.ld`. Nothing in the checkout is
changed. compiler-rt's builtins are linked too (since milestone N: f64 is
soft float), the archive klausscpu-runtime's build-builtins.sh installs in
the toolchain, or the bare-metal kit's copy.
- `print` writes to the UART (a `\n` goes out as CR LF). Since K5 the
  runtime sends each byte itself, testing TX_BUSY and storing the byte
  with interrupts off, so a handler that prints can't make a byte of the
  main program's land while the transmitter is busy (it would be lost). A
  panic prints its message there too and halts, as `main` does when it
  returns; `main`'s result (or a panic's 101) is left in r12, where the
  debugger and the board's tools see it.
- The heap is picolibc's `malloc` over the RAM after the program, and
  `--leak-check` reports at the end, as on Linux. `--checked` works too:
  the stack is the 64 KiB that klausscpu.ld leaves at the top of RAM
  (`__heap_end` to `_stack_top`).
- crt0 shows its progress on the LEDs (0x1111 to 0x4444, then 0) before
  `main` runs.

### 7-segment patterns (`use display;`)

`use display;` (lib/display.kl, a module: see "Modules") computes segment
patterns for the eight-digit display: a `u64` with one byte per digit, byte
0 the rightmost, bits 0..6 the segments a..g and bit 7 the decimal point.
The functions are pure (no register access, no `use board;` needed), so
they run and test on every target; showing the result takes the display's
`SEG_RAW` register (`Seg7.raw = display.text("HELLO");`, bitstreams with
`Timer.cpu_features.seg_raw`, from seg7raw_release_8ad3039). For the hex
registers (`Seg7.all` and the rest), `display.bcd` gives decimal digits.

| Item | Gives |
|---|---|
| `display.text(s: str) -> u64` | `s` left-aligned, blank-padded; a `.` lights the previous digit's point (`"12.34"` takes 4 digits); past 8 digits dropped |
| `display.dec(n: i64) -> u64` | `n` right-aligned, `-` for negatives; all `-` if it needs more than 8 digits |
| `display.fixed(n: i64, places: u64) -> u64` | like `display.dec` with the point `places` digits from the right, zero-padded (`display.fixed(-5, 2)` shows `-0.05`) |
| `display.float(x: f64, places: u64) -> u64` | `x` rounded to `places` decimals as `fmt.fixed` rounds it (to nearest from its exact value, a tie to even; the sign kept, `-0.0`), as `display.fixed` shows it; all `-` for NaN, the infinities and what doesn't fit |
| `display.hex(n: u64, digits: u64) -> u64` | the low `digits` (1 to 8) hex digits, with `b` and `d` in lower case |
| `display.glyph(c: u8) -> u8` | the segments of an ASCII character (the table is in lib/display.kl; unknown characters give `-`) |
| `display.put(segs, i, glyph)`, `display.digit(segs, i)` | replace or read digit `i` (0 the rightmost) |
| `display.bcd(n: u32) -> u32` | `n` in binary-coded decimal (1234 is `0x1234`) for `Seg7.all`, `low` and `high`; the low eight digits of a larger `n` |
| `display.SEG_A` .. `display.SEG_G`, `display.SEG_DP` | the segment bits (u8) |
| `display.BLANK`, `display.DASHES` | all blank, all `-` (u64) |

examples/display_art.kl draws patterns as ASCII art; examples
seg7_counter, every_counter, irq_blink and reaction show counts with
`display.bcd`.

### The UART (`use uart;`)

lib/uart.kl, for bare metal, is the UART byte by byte (`print` already
writes to it): each write waits for the transmitter (a byte written while
it is busy is lost).

| Item | Does |
|---|---|
| `uart.putc(c: u8)`, `uart.puts(s: str)` | send a byte, a str; `'\n'` goes as `"\r\n"` |
| `uart.write_byte(b: u8)` | send a byte as it is |
| `uart.getc() -> u8` | the next byte received, waiting for one |
| `uart.try_getc() -> Option<u8>` | `Some(b)` if a byte has come, else `None` at once |
| `uart.ready() -> bool` | whether a byte has come |
| `uart.read_line(line: *String)` | a line typed at a terminal, into `line` (emptied first): echoed; Backspace and DEL erase the last character, Ctrl-U the line; other control bytes ignored; Enter (CR, LF, or CR LF counted once) ends it, not stored |

Under Linux the UART is the kernel's console, which /dev/klausscpu-mmio
doesn't allow: a klausscpu-linux program that calls one of the module's
functions gets an error at the call (once per function), which names the
register and the place in lib/uart.kl. Generally, a register Linux refuses
inside one of klc's libraries is allowed there, and a call from the
program's code of a library function that uses one (directly or through
the library's other functions) is the error: a library can have functions
for bare metal beside portable ones (lib/random.kl's `hardware`).
examples/uart_hello.kl uses it; tests/run/uart_shell.kl and uart_poll.kl
type into it (`// uart-in:`: klausscc's `--uart-in` on bare metal, the
mock's RX FIFO on the PC, where TX_DATA writes to stdout).

### Numbers padded to a width (`use fmt;`)

lib/fmt.kl writes numbers as `print` and `append` can't: hex (lower case)
and binary padded with zeros, decimal padded with spaces, to at least a
width (nothing is cut). Pure code, on every target; it allocates nothing.

| Appends to a String | Prints | |
|---|---|---|
| `fmt.hex(s: *String, n: u64, width: i64)` | `fmt.print_hex(n, width)` | `fmt.hex(&s, 0xBEEF, 8)` is `0000beef` |
| `fmt.bin(s, n: u64, width)` | `fmt.print_bin(n, width)` | `fmt.print_bin(5, 8)` prints `00000101` |
| `fmt.dec(s, n: i64, width)` | `fmt.print_dec(n, width)` | right-aligned: `fmt.dec(&s, -42, 6)` is `   -42` |
| `fmt.udec(s, n: u64, width)` | `fmt.print_udec(n, width)` | all of u64's range |
| `fmt.hex_fill`, `bin_fill`, `dec_fill` (`..., fill: u8`) | `fmt.print_hex_fill`, `print_bin_fill`, `print_dec_fill` | another padding character (printable ASCII); a decimal's zeros go after the sign: `-00042` |
| `fmt.fixed(s, x: f64, places: u64, width)` | `fmt.print_fixed(x, places, width)` | Rust's `{:.N}`, exactly rounded (a tie to even): `fmt.fixed(&s, 3.14159, 2, 0)` is `3.14` |
| `fmt.sci(s, x: f64, width)` | `fmt.print_sci(x, width)` | Rust's `{:e}`, the shortest digits (Q2): `fmt.sci(&s, 1234.5, 0)` is `1.2345e3` |
| `fmt.sci_fixed(s, x: f64, places: u64, width)` | `fmt.print_sci_fixed(x, places, width)` | Rust's `{:.Ne}`, exactly rounded (a tie to even): `fmt.sci_fixed(&s, 1234.5, 2, 0)` is `1.23e3` |

examples/switch_watch.kl and tests/hw/switch_watch.kl print the switches
with `fmt.print_bin(sw as u64, 16)`; tests/run/fmt_numbers.kl tests the rest.

### str helpers (`use text;`)

lib/text.kl, pure code on every target, allocating nothing. What it
returns is a view of the str given (the one-input rule); a split keeps
only a position (`pub struct Split`, its fields the module's own), and
takes the str again at each step.

| Item | Gives |
|---|---|
| `pub enum ParseError { Empty, Bad, TooBig }` | why `parse_int` couldn't read a number: no digits; a byte that isn't one; outside i64's range (`parse_float`: `Empty` or `Bad`) |
| `text.parse_int(s: str) -> Result<i64, ParseError>` | decimal (`42`, `-7`, `+7`) or hex after `0x`/`0X` (`-0x10`), nothing else (no spaces, no `_`) |
| `text.parse_float(s: str) -> Result<f64, ParseError>` | Rust's `parse::<f64>()`: `2.5`, `-1e-3`, `.5`, `inf`, `NaN`; the nearest f64 |
| `text.trim(s)`, `trim_start(s)`, `trim_end(s)` | `s` without spaces, tabs, CRs and LFs at the ends |
| `text.starts_with(s, p)`, `ends_with(s, p)`, `contains(s, p)` | bool |
| `text.find_char(s, c: u8) -> Option<i64>`, `text.find(s, p) -> Option<i64>` | the first index, or `None` |
| `text.split(sep: u8) -> Split`, `text.next(sp: *Split, s) -> Option<str>` | the next field between separators, empty ones included; `None` after the last; also the method `sp.next(s)` |
| `text.next_word(sp, s) -> Option<str>` | the next non-empty field, `None` when none is left; also `sp.next_word(s)` |
| `text.is_space(c: u8) -> bool` | space, tab, CR or LF |

Split's separator is kept as an i64: as a u8 the one-input rule would
count the `*Split` as something `next`'s str could view. tests/run/
command_dispatch.kl parses its commands with it; tests/run/text_helpers.kl
tests it, tests/fail/text_borrow.kl that a trimmed view of a String keeps
the String from growing.

### Random numbers (`use random;`)

lib/random.kl: a seeded generator, xorshift64\* (its seed spread by
SplitMix64's finalizer), the same numbers for a seed on every target; not
for secrets.

| Item | Gives |
|---|---|
| `pub struct Rng` (its state is private) | a generator (a value: a copy goes on from the same state) |
| `random.seed(n: u64) -> Rng` | a generator seeded with `n` |
| `random.next(r: *Rng) -> u64` | the next 64 bits; `rng.next()`, `rng.below(n)` and `rng.range(lo, hi)` are these as methods |
| `random.below(r, n: u64) -> u64` | 0 to `n` - 1, by rejection: no modulo bias (`n` 0 panics) |
| `random.range(r, lo: i64, hi: i64) -> i64` | `lo` to `hi` - 1 (`hi <= lo` panics); i64's whole range works |
| `random.hardware() -> u64` | 64 bits from the TRNG (bare metal): checks CPU_FEATURES bit 20 (panics without a TRNG, as on klausscc's emulator), turns it on, reseeds after a failed health test, polls READY (at most a million times, then panics), reads TRNG_DATA |
| `random.from_hardware() -> Rng` | a generator seeded from the TRNG (bare metal) |

The TRNG's registers aren't `linux` in lib/board.kl (the driver doesn't
allow them), so under klausscpu-linux a call of `hardware` or
`from_hardware` is a compile error, and the generator works. Tests:
tests/run/random_rng.kl (the sequence for a seed, checked against a
reference; bounds and coverage), tests/hw/random_hardware.kl (the TRNG
protocol on the mock), tests/run/random_no_trng.kl, tests/fail/
random_linux.kl.

### Hardware tests (`use mock;`)

lib/mock.kl: a `test fn` on the PC or the Mac sets registers, lets time pass on a clock of the mock's
own, and looks at what the program wrote. The guide's chapter 15 has an example and the whole table;
SELF_HOSTING_PLAN.md §166 the rules.

| Item | Does |
|---|---|
| `mock.start(main)` | starts the program under test; it runs only while the test lets time pass |
| `mock.run_for(20 ms)`, `mock.run_until(\|\| ..., 1 s)` | time passes |
| `mock.set(Board.switches, 5)`, `mock.after(5 ms, \|\| ...)`, `mock.type_text("on\n")` | the world outside: what the program reads |
| `mock.last(Board.leds)`, `mock.writes(Board.leds)`, `mock.output()`, `mock.dropped()`, `mock.now_us()` | what the program did, and when |

`klc test` for bare metal, and with real registers, skips these tests and counts them. Tests:
tests/klctest/mock_*.kl, tests/fail/mock_*.kl, tests/rt/mock.c (the runtime alone).

### Hash tables, processes and ASCII (SH0: `use collections;`, `hash`, `process`, `ascii`)

Four libraries for a compiler written in Kl (SELF_HOSTING_PLAN.md, SH0). Each is a module of its
own, so no existing program's IR changes: klc emits every function, struct and extern of a loaded
module, used or not, which is why none of this is in `os` or `text`. A program's own `use hash;`
(or `collections`, `process`, `ascii`) finds the program's own file of that name first, as for every
library since milestone W, **but** klc's `collections` uses klc's `hash`, so a program with its own
`hash.kl` that also uses `collections` has two modules named `hash`, whose items share one namespace: a
name both define is refused ("defined twice"); name your module differently. Later additions to these four modules change the IR
of the programs that use them (SELF_HOSTING_PLAN §8, SH0-f).

| Item | Gives |
|---|---|
| `hash.Hash` (`fn hash(self, h: *hash.Hasher)`), `hash.Hasher` (`new`, `write_u64`, `write(bytes)`, `finish`) | what a key type implements; impls for the integer types, `bool`, `String`, `(A, B)`, `(A, B, C)`, `Option<T>` and `[dyn]T`. **A fixed hash** (FxHash's step over 8-byte words and a murmur finalizer, no seed): the same on every run and target; not for keys an attacker chooses. `hash.of_str(s)`, `hash.hash_key(&k)` |
| `collections.HashMap<K, V>` (`K: hash.Hash + Eq`) | `new`, `with_capacity`, `insert` (the old value back), `get`, `get_mut`, `contains_key`, `remove`, `get_or_insert_with(k, f)` (`entry().or_insert_with`), `clear`, `len`, `is_empty`, `keys()`, `values()`, `values_mut()` (slices), `get_index_of`, `value_at`, `key_at` (`K: Copy`) |
| `collections.HashSet<K>` | `new`, `insert` (true if new), `contains`, `remove`, `clear`, `len`, `as_slice()` |
| `collections.StrMap<V>`, `collections.StrSet` | the same with **`str` lookups**: the keys are copied into Strings on first insert. `StrSet.intern(s) -> i64` numbers each distinct text |
| `process.Command` | `Command.new(prog).arg(a).args(xs)` (each call takes the command and gives it back), `.status()` (inherited streams), `.output()` (stdout and stderr captured together, stdin from /dev/null) -> `process.ExitStatus` (`success`, `code`, `signal`) and `process.Output { status, stdout, stderr }` |
| `process.temp_file(prefix, suffix)`, `temp_dir(prefix)`, `remove_dir`, `is_file`, `is_dir`, `canonicalize` | random-named files made with `O_EXCL` (mode 0600; directories 0700) in `$TMPDIR` or `/tmp`; the caller removes them |
| `ascii.is_digit`, `is_alpha`, `is_ident_start`, ..., `digit_value(c, base)`, `parse_u64(s, base)`, `len_utf8(lead)` | a lexer's character classes; `parse_u64` reports overflow exactly |

A table keeps its entries in insertion order (dense arrays with an open-addressed index on the side:
linear probing, at most 3/4 full, backward-shift deletion), so its iteration order depends only on the
operations, never on the hash; `remove` is IndexMap's `swap_remove`. `process` is for the Linux
targets (it needs `use os;` for `os.Error`); `use process;` on bare metal is an error. A `str` can't
be a key and a view struct can't either (OPEN_ITEMS_HISTORY §1h). Tests: `klc test lib/hash.kl` and `lib/ascii.kl`, and tests/libtests/collections_tests.kl and
process_tests.kl (in files of their own, so that no test-only item is in the library), tests/run/hashmap_*, strmap_wordcount, hashset_basic,
hash_order_deterministic, os_command_*, os_tempfile, and tests/fail/hashmap_*.

### Files, directories and child processes (SH6a: `use fs;`, `use child;`)

Two more modules for the tools written in Kl (SELF_HOSTING_PLAN.md §62), for the Linux targets
only (`use fs;` and `use child;` on bare metal are errors). Like SH0's, each is a module of its
own, so no existing program's IR changes; both use `os` for `os.Error` and `child` uses
`process.ExitStatus`. Every failure is an `os.Error`, and `fs.io_text(e)` prints it as Rust's
`io::Error` does: `No such file or directory (os error 2)`.

| Item | Gives |
|---|---|
| `fs.lstat(path)` -> `fs.Meta { kind, mode, nlink, uid, gid, size }`, `fs.FileKind` (`File`, `Dir`, `Symlink`, `Other`) | the metadata of a path without following a link; `mode` is the permission, setuid, setgid and sticky bits |
| `fs.read_dir(path)` -> `[dyn]fs.DirEntry { name, kind }` | a directory's entries in the system's order, without `.` and `..` |
| `fs.rename`, `fs.chmod(path, mode)`, `fs.fchown(&file, uid, gid)`, `fs.readlink`, `fs.exe_path()` | C's `rename`, `chmod`, `fchown` (on an open `os.File`; `-1` leaves an id), `readlink` and `/proc/self/exe` |
| `child.Command` | `new(prog)`, `arg`, `args`, `env(k, v)`, `env_remove`, `env_clear`, `stdin`/`stdout`/`stderr(child.Stdio.Inherit \| Piped \| Null)`, `pipe_to(fd)`, `pipe_from(fd)` (another descriptor of the child), `process_group()`, `spawn()` -> `child.Child { pid, stdin, stdout, stderr, extra }` (this process's ends as descriptor numbers, -1 for none) with `wait`, `try_wait`, `kill(sig)`; as Rust's `Command`, the last change of a variable wins and `env_clear` drops the earlier ones, and as Rust's `Child` (so a `var`), it keeps the status once `wait` or `try_wait` has it, and `kill` then sends nothing |
| `child.poll(fds, ms)`, `PollFd`, `POLLIN`..., `set_nonblocking`, `read_fd`, `write_fd`, `write_all`, `read_exact`, `close_fd`, `wait`, `try_wait` (a positive pid only), `kill(pid, sig)` (a negative pid is a group; 0, -1 and a pid outside C's `pid_t` are refused), `ignore_sigpipe()` | what a server loop over several pipes needs; `read_exact` returns how many bytes it got (fewer than asked only at the end of the stream) |

The runtime's helpers for both are in klrt.c's `KL_PROCESS` part (new functions `kl_os_lstat`,
`kl_os_spawn2`, ...; of the existing ones only `kl_os_wait` changed: it refuses a pid that isn't a
positive `pid_t`), compiled for a program that loads
`process`, `fs` or `child`. Tests: tests/libtests/fs_tests.kl and child_tests.kl, tests/fail/
fs_baremetal.kl and child_baremetal.kl.

### Interrupts (K5)

A program can do work when an interrupt arrives: on bare metal with an
`interrupt` handler for one of KlaussCPU's interrupt sources, and on every
target with `every N ms`, which runs periodically. It shares data with them
through `shared` variables and keeps them out with `critical`.

```
use board;

shared var ticks: u32 = 0;              // the handler writes, main reads
var pattern: u16 = 0x00FF;              // only the handler uses it

interrupt Timer.tick {                  // bare metal: the timer, source 0
    ticks += 1;
    if ticks % 25 == 0 {
        pattern = !pattern;
        Board.leds = pattern;
    }
}

fn main() {
    Timer.period = 1_000_000;           // 100 MHz cycles: every 10 ms
    Timer.mask.timer = 1;               // the handler is installed already
    wait until ticks >= 100;            // sleeps until the handler has run 100 times
    Timer.mask.timer = 0;
    let t = critical { ticks };         // read with interrupts off
    print("ticks: ", t, "\n");
}
```

The portable form of periodic work is `every`, which runs the same way
under Linux (from a timer signal) and bare metal (from the timer
interrupt):

```
use board;
shared var count: u32 = 0;

every 100 ms {
    if count < 20 {
        count += 1;
        Seg7.all = count;
    }
}

fn main() {
    wait until count == 20;
    print("counted to ", count, "\n");
}
```

The demos are examples/irq_blink.kl (the LEDs blink from the timer
interrupt while the main program counts on the 7-segment display),
examples/every_counter.kl (the portable counter) and
examples/irq_register_stress.kl (below).

**Top-level variables.** `var NAME: T = value;` and `let NAME: T = value;`
at the top level are global variables, visible in every function (a local
of the same name hides one). The type may be left out, as for locals. The
value must be a constant, worked out by the compiler: literals, `null`,
`[]`, enum variants without values (C-like ones, `None`), function names, top-level `let` constants (in
any order; below), integer arithmetic, compares and casts of them (with
the same wrapping rules as at run time; division by zero is an error), and
arrays and structs of them. A `let` can't be changed or pointed to. A top-level variable can't have the name of a
function, built-in, type or device.

**`shared var`.** `shared var ticks: u32 = 0;` declares a variable that
the main program and handlers both use. Every access to it is a volatile
load or store, so neither side keeps it in a register: each read sees the
other side's last write. That includes reading or writing an element
(`ring[i] += 1` is a volatile load and store), copying a whole array (a
volatile memcpy), `for x in ring` (which copies first) and each test of a
`wait until`.
- A shared variable is an integer, f64, bool or C-like enum, which one load
  or store reads or writes whole; or a fixed array of them (each element is
  accessed on its own, so a whole-array copy could see a handler's update
  half done: it must be inside `critical`); or a struct, tuple or enum with
  values, or an array of those, none with an owner, a view, a function or a
  `Drop` in it (R2). A struct takes several loads, so the main program uses
  one, or a field of one, only inside `critical`; its copy is an ordinary
  memcpy there.
- It can be pointed to (`&ticks`), sliced (`ring[..]`) or lent to a method
  only inside `critical` and in handlers, and the view must be finished
  with before the `critical` ends. Elsewhere, copy it into a local.
- A whole-array copy is a loop of volatile loads and stores of the element
  type, never a memcpy, which may copy bytes and tear an element.
- **Shadowed registers** are shared state too (the compiler's copy). In a
  program with handlers, every write to a `shadowed` register runs with
  interrupts off from reading the copy to writing the register, so a
  handler's write can't be lost in between. An acknowledge to a shadowed
  register updates the copy.
- `shared let` is an error (a `let` never changes).

**The rules for handlers.** These are compile errors, checked over the
handler's body and every function it may call (directly, or as a function
value it names or reads from a top-level variable):
- **No heap**: `alloc`, `free` and `append` (strings and `[dyn]` arrays
  grow with malloc). An interrupt may arrive while the main program is
  inside malloc, and under Linux malloc isn't async-signal-safe.
- **Shared or private**: a `var` that a handler and the main program both
  use, one of them writing it, must be `shared`: otherwise the compiler
  may keep it in a register on either side, and neither would see the
  other's writes. A `var` only handlers use (`pattern` above) and `let`
  constants are fine. (Taking a variable's address, or slicing a global
  array, counts as writing it.) The message names both uses.
- **No lost updates or half-done arrays in the main program** (R1):
  outside `critical` it can't update (`x += e`, `x = e` with `e` reading
  `x`) a `shared` variable a handler writes, nor copy a whole shared array
  a handler writes, nor assign one a handler uses. An atomic operation or
  `critical` does it. The guide's chapter 19 lists what this doesn't catch.
- **No waiting where nothing can run**: a `wait until` on shared
  variables in a function called from a handler or inside `critical`, or
  in a program with no handler at all, could never end.
- **No INT_MASK writes** in a handler (below).

**`shared queue events: [16]Event;`** is a queue between handlers and the
main program: `events.push(e)` (false when full: `e` is dropped and counted
in `events.lost`), `events.pop()` (an `Option`), `events.len`, and
`wait events`, which sleeps until there is one (`within 100 ms`: an
`Option`, or `else { ... }`, as `wait change`'s). Both sides may push and pop;
each operation runs in a `critical` of its own outside a handler. The code
is lib/queue.kl, loaded only for a program that declares a queue (about 130
bytes on bare metal for the first).

**`interrupt Dev.source { ... }`** is an interrupt handler, for bare metal
(`--target klausscpu-none`) only. Under Linux the kernel owns every source
a program could use (the timer, Ethernet/SD and VGA vsync; the blitter's
can't be given to user space), so on klausscpu-linux and x86_64 an
`interrupt` is an error whose message points to `every`.
- **Sources.** A device declares its interrupt sources:
  `interrupt NAME = N;` with N from 0 to 3 (KlaussCPU's interrupt
  controller has four), optionally with an acknowledge,
  `interrupt NAME = N ack Dev.reg = V;`, which the handler writes before
  its body runs. lib/board.kl declares the four on `Timer` (the interrupt
  controller), from lib/board.overrides:

  | handler | source | acknowledge |
  |---|---|---|
  | `Timer.tick` | 0, the periodic timer (`Timer.period` cycles) | none: the dispatch clears it |
  | `Timer.blitter` | 1, the blitter's DONE | `Blit.status = 2` (DONE is write-1-to-clear) |
  | `Timer.int2` | 2, Ethernet and the native SD controller (`Timer.int2_en`) | none: the handler must clear the device's pending bits |
  | `Timer.vsync` | 3, VGA vsync | `Vga.status = 2` (VSYNC_PENDING) |

  Sources 1 to 3 are level-triggered: if the device's pending bit isn't
  cleared before the handler returns, it runs again at once.
  board.kl has a `Vga` device for that (VGA_CTRL's `vsync_irq_en` turns
  the interrupt on at the device).
- **Installing and unmasking.** Before `main` runs, the start-up code
  stores each handler's entry address in its `INT_VECn`. Unmasking is the
  program's: it sets up the device (`Timer.period = ...`) and unmasks the
  source (`Timer.mask.timer = 1`) when it is ready, and masks it again
  with `Timer.mask.timer = 0`. I chose this over a new statement because
  the registers are already there, checked, and the program decides when.
- **How a handler runs.** The hardware takes an interrupt between two
  instructions: it pushes one doubleword (the resume PC, the flags Z/S/C/V,
  INT_MASK and the interrupt-enable bit), clears the source's INT_MASK
  bit, and jumps to INT_VECn. It saves no register. klc's entry
  (`kl_irq_entry_N`, in module asm) pushes all sixteen general registers,
  runs `di` (after the first push, so that no other source nests: the
  hardware leaves interrupts enabled), and calls the body, a normal
  function (`kl_irq_body_N`), which first writes the acknowledge. Then it
  pops the registers and returns with `iret`, which restores the PC, the
  flags, INT_MASK and the enable bit. (Another unmasked source can still
  come in the two instructions before the `di`; it runs to its own `iret`,
  which restores everything, so that is harmless.) SP is the interrupted code's; the
  back end never keeps data below SP, so the pushes clobber nothing. So a
  handler runs with interrupts off, and may `return`.
  - The body would preserve R4–R7 and R15 itself (the C ABI); the entry
    saves them too, for ten instructions, so nothing depends on it.
  - The evidence is examples/irq_register_stress.kl, run on the emulator
    at -O0 and -O2 by the suite. The main program does register-heavy
    arithmetic (fourteen values live in a loop, with compares and
    branches: at -O2 it uses every register r0–r15) while a timer
    interrupt arrives every 2003 cycles (on the emulator about 19 000
    interrupts at -O2 and 32 000 at -O0). The
    handler also uses every register and calls a function. Every result
    is compared with the same work done inside `critical`. As a check of
    the test itself, I built compilers whose entry left out one register
    at a time. Leaving out any of r0–r3 or r8–r14 made the test fail (wrong
    results, a hang or a crash); leaving out r4–r7 or r15 didn't (the body
    saves those).
  - `iret` restores INT_MASK as it was when the interrupt came, so a
    write to it in a handler would be undone: that is a compile error
    (also in a function the handler calls). To stop a source from its
    handler, turn it off at the device (VGA's `vsync_irq_en`), or let the
    main program mask it.
- At most one handler per source; `every` uses source 0, so it can't be
  combined with `Timer.tick`.

**`every N ms { ... }`** (or `N s`) at the top level runs its body about
every N milliseconds, from the program's start until it ends. N from 1 to
42949 ms on every target (the bare-metal limit: TIMER_PERIOD is a 32-bit
count of 100 MHz cycles). The first run comes within N ms of the start.
Since milestone Q a program may have several: a dispatcher runs each when
its period is up (one after another, in declaration order; none interrupts
another), on bare metal from a timer ticking at the gcd of their periods,
under Linux (since milestone Q2) from a one-shot timer for the next due one.
- **Bare metal**: the timer interrupt. Before `main` the start-up code sets
  `TIMER_PERIOD` to N × 100 000 cycles, installs `INT_VEC0` and unmasks
  source 0; the body is a handler as above. A program that writes
  `Timer.period` or `Timer.mask` changes it.
- **Linux** (the board, and x86_64 for tests): `setitimer` with SIGALRM
  (several: a POSIX timer, `timer_create` and `timer_settime` with
  `TIMER_ABSTIME` on CLOCK_MONOTONIC, signalling SIGALRM), and the body
  runs in the signal handler. That preempts the main program
  wherever it is, like an interrupt; SIGALRM is blocked while the body
  runs, so it doesn't nest, as on bare metal. The timer stops before the
  program exits. The body runs only async-signal-safe code: besides the
  rules above, the runtime's `print`, panics and register accesses (the
  /dev/klausscpu-mmio ioctl, or the PC's mock) use only write(2), ioctl,
  open and sigprocmask, and errno is saved around the body. A panic in
  the body exits at once with `_exit` (after the leak report, with
  `--leak-check`).
- **Output.** Once an `every` runs, `print` is unbuffered: each piece is
  one write(2), in program order, so the main program's and the handler's
  output interleave as they were printed. A `print` with several values is
  several writes, and the handler may print between them; put it in
  `critical` if that matters.

`critical` followed by `{` always starts a critical block (outside
conditions), so a struct named `critical` can't be built with a literal.

**`critical { ... }`** runs its block with interrupts off, or under Linux
with SIGALRM blocked, and restores the previous state on every way out: the
end of the block, `return`, `break` and `continue` (a panic just ends the
program). It is an expression: `let t = critical { ticks };` takes the
value before the state is restored. Critical blocks nest; an inner one
leaves interrupts off. Bare metal it is the CPU's `di` (which returns the
old enable bit) and `ei`; under Linux, sigprocmask; in a hosted program
without `every` there is nothing to turn off. In a handler, which already
runs with interrupts off, it has no effect, and klc warns.

**`wait N ms`** (or `s`) lets a time pass, asleep where it can; N is any
integer expression (`wait n * 2 ms`), and 0 or less doesn't wait. It works in
every program and on every target, by the cycle counter on bare metal and the
system's clock elsewhere, and is never early. Handlers run meanwhile, so in
a handler or `critical`, or a function they call, it is an error.

**Tasks**: `task blink { ... }` declares a job that runs beside the others, `run
blink, watch;` (or `run;`, every task) starts them and returns when all have
ended. They take turns, only at a `wait`: nothing changes between two waits, and no view of
what a top-level variable owns may be in use across one. Each has a stack of its
own (64 KB on bare metal, 256 KB elsewhere), and an overflow is told, by a guard page
or, on bare metal, by a check at the start of functions. `run` in a task, and tasks
that all wait for one another, are told too. A program without a task is
compiled as before. The guide's chapter 19.

**`wait until` on shared variables** sleeps. When the condition reads
`shared` variables and only locals, constants and arithmetic otherwise
(no registers, calls or pointers), only a handler can make it true. Then
the wait tests the condition with interrupts off, and if it's false
sleeps until an interrupt is pending (bare metal `WAIT`, which wakes the
CPU without taking the interrupt while they're off; Linux `sigsuspend`),
turns interrupts on so that the handler runs, and tests again. An
interrupt between the test and the sleep can't be missed. A condition that
also reads a register (`wait until ticks > 3 || Board.switches != 0`)
polls, as in K4. Waiting for a shared variable where interrupts are off,
inside `critical` or in a handler, could never end: that is an error.

### Waiting for a register to change

`wait change` waits until a register, or a field of one, changes, with an
optional timeout:

```
use board;

fn main() {
    var sw = Board.switches;
    loop {
        // The new value, or on a timeout the `else` block's.
        let now = wait change Board.switches from sw within 5 s else { break };
        print("switches: ", now, "\n");
        sw = now;
    }
    // One switch: a bool field.
    let up = wait change Board.switches.sw0 from false within 500 ms else { false };
    // No timeout: wait as long as it takes.
    let v = wait change Board.switches;
}
```

`wait change REG [from OLD] [within T ms|s [else { ... }]]` is an
expression:
- **REG** is `Dev.reg` or `Dev.reg.field`. The wait compares only those
  bits: a field's (one switch), or the register's width.
- **`from OLD`** (OLD binds tighter than comparisons and `&&`/`||`, so
  `wait change R from x == y` compares the new value with y) is the
  value to differ from, of the register's or
  field's type (a u16 for `Board.switches`, a bool for
  `Board.switches.sw0`). Without it the register is read when the wait
  starts, and the wait is for the next change; a change between your last
  look and the wait is then missed, which `from` avoids (keep the last
  value you saw, as above).
- **`within T ms`** (or `s`): T is any integer expression, so the time
  left can be computed. 0 checks once; a negative T counts as 0. An `else`
  block after it runs when the time passes without a change; without one
  (milestone O) the wait gives an `Option`: `Some(new value)`, or `None` on
  a timeout.
- **The value** is the register's or field's new value, or the `else`
  block's value. The `else` block has the same type (`else { sw }`), or
  never completes (`break`, `return`), or gives nothing: then the whole
  expression gives nothing and is a statement
  (`wait change Board.switches within 1 s else { print("idle\n"); };`).
  Without `within` it is always the new value.
- **Checks**: the register must be readable and not `consuming` (each
  sample is a read); a constant OLD must fit the field (`from 2` on a
  1-bit field is an error); T must be an integer. Under Linux
  (klausscpu-linux) the register must also be `waitable`: in lib/board.kl
  only `Board.switches` (and its fields), the one input that changes by
  itself. On bare metal and the PC any readable register can be waited
  for, as any can be read there.

Why this form: Kl has no generic `Option` or result enum, and a built-in
one would need a variant type for every register type. The two outcomes
are two ways to go on, so the timeout is a branch, as in Rust's `let ...
else`: the usual case reads as a plain value, and the `else` block,
checked like an `if`'s `else`, can give a value, leave the loop or
return. On a timeout the register still has the old value, so nothing is
lost by not having it there. `from` is a word rather than an argument
list because the old value is optional and the register isn't a value
(`wait change(Board.switches, sw, 5000)` would look like a call that reads
it once).

**How it runs.** Every target calls the runtime's `kl_mmio_wait`:
- **The board's Linux**: the driver's `KLMMIO_WAIT` ioctl, which samples
  the register in the kernel about every 10 ms, so the program sleeps
  (no CPU) until the change. A signal ends the call with EINTR (an
  `every` timer's SIGALRM, each period); the runtime then goes on for the
  time left, measured with CLOCK_MONOTONIC, so a timeout lasts as long as
  it says whatever the signals. A wait longer than the driver's limit (an
  hour) is several calls. On a kernel without the ioctl (ENOTTY), or for
  a register the driver can't wait for (EPERM: a program's own `device`
  marked `waitable`), the runtime polls instead: a read every 10 ms, with
  nanosleep between. So programs work on older kernels too, at some cost
  in CPU. Other errors panic, naming the register, as reads do.
- **Bare metal**: a loop of volatile reads, timed by CLOCK_MS. It doesn't
  touch interrupts: handlers run while it polls. In a handler or
  `critical`, where they don't, a wait with a timeout still ends (the
  clock runs), and so does one for an input such as the switches. One
  without a timeout for a register only the program writes (`wait change
  Board.leds` in `critical`) never ends: klc warns about a wait without
  `within` for a writable register there (directly in the handler or
  `critical` block, not through calls). The same holds under Linux,
  where the ioctl just sleeps with SIGALRM blocked.
- **The PC**: the mock models the driver (a sample at once, then every
  10 ms of real time, EINTR on a signal), with the changes KL_MMIO_MOCK
  scripts.

Waiting is allowed in `every` and interrupt handlers (it uses no heap, and
the Linux runtime's calls are async-signal-safe), but it holds up the
program for as long as it waits there.

examples/switch_watch.kl prints each change of the switches for 60
seconds, and the LEDs follow the switches.

### Equality, constants and loop control

Four gaps closed after K6 (Graham: "Let's fix those gaps in the language
and the guide now").

**`==` and `!=` on any values.** Two values of one type compare by
content:
- str and String with each other (either way round): the same bytes;
- arrays `[N]T`, slices `[]T` and `[dyn]T` of one element type with each
  other: the same length and equal elements. Two arrays of different
  lengths are different types: comparing them is an error that suggests
  slices. A str doesn't compare with a `[]u8`;
- structs field by field, in order; tagged unions by variant (the same
  tag) and then that variant's values;
- integers, bools and C-like enums by value, pointers and function values
  by address, alone or inside any of the above.

Every value type is comparable (only `()` isn't), so the check that each
part of a type is comparable, which names the part, has nothing to reject
yet. An array literal takes its type from the other operand (`bytes == [1,
2]` for `bytes: []u8`). Each operand is evaluated once, left first; the
left one is copied first when evaluating the right one might change it.
The orderings `<`, `<=`, `>`, `>=` stay integer-only.

Lowering: a scalar is one `icmp`. Otherwise klc generates a comparison
function per type, `@kl.eq.N`: for sequences `(ptr, len, ptr, len)` (equal
lengths, then the elements), for structs and tagged unions two pointers.
Where the bytes are all there is to compare (integers, C-like enums,
pointers and function values, and arrays and structs of them without
padding) it is one `memcmp`, never with a null pointer (an empty `[dyn]`);
otherwise field by field and element by element, so padding, a bool's
spare bits and a tagged union's unused payload bytes never matter. A
`shared` array operand is read element by element, each read volatile, as
every read of it is (not atomically as a whole: use `critical`). `wait
until buf == [1, 2]` on a shared array sleeps between tests like any wait
for an interrupt (and is an error inside `critical`).

**Constant array lengths.** The length in `[N]T` and the count in `[x;
N]` are constant integer expressions: integer literals, top-level `let`
constants, C-like enum variants (`Color.Last as i64 + 1`), `.len` of
constant arrays and strings, and the integer operators and `as` on them.
They are checked and folded as top-level initial values are (the
checker, then `fold_const`), so the arithmetic is Kl's (wrapping, typed
literals). Lengths in struct fields and enum payloads are worked out
before the struct layouts are known (and before the check for a struct
that contains itself), so there a length is computed from integers only:
a struct, a field of a struct constant, a call or a `var` in one is an
error that names it (once, however many lengths use it). Elsewhere (in
signatures, globals, locals, `[x; N]`) any constant expression works,
`[CONF.size]u8` included. A negative length, one above i64's largest
(`.len` is an i64), a local variable (`[0; n]`; a local of the same name
doesn't fall back to a constant), or anything not constant is an error.

**Constants built from constants.** A top-level `let` may use other `let`
constants in its initial value, declared before or after it: `let B = A *
2; let A = 4; var t: [B]u8 = [0; B];`. Each constant is evaluated when
something first needs it (an array length while types are resolved, or
the checker), once. A cycle is an error naming it: `the constant `A`
depends on itself: `A` uses `B`, which uses `A`` (from the one declared
first). A constant's dependencies are evaluated first, leaves first, by a
loop rather than recursion, so a long chain (each constant using the next)
needs no deep stack; klc also runs its work on a 64 MB stack. A constant
that failed gives its users no second error. Struct, array, str and
function constants work, and so do `.len`, indexing and fields of
constants in an initial value (`let FIRST = TABLE[0];`, `let X0 =
ORIGIN.x;`). A `var` in an initial value is an error that says only `let`
constants are compile-time values.

**Loop control.**
- `break VALUE` gives a `loop` a value: `let x = loop { ...; break 5; };`.
  The `break` values have one type, as `if` and `match` arms do: a literal
  takes the type of the other `break`s or the context (`let x: u8 = loop {
  break 200; };`; when a literal came first, the loop is checked again with
  the later type), and every other `break` of that loop must give the same
  type, and a plain `break;` in a loop with
  a value is an error, as is a value in a `while` or `for`. A `loop` with
  no `break` still has the never type. The value is computed (and stored)
  before the deferred statements of the scopes the `break` leaves run.
- `a..=b` in `for` includes `b`. It never computes `b + 1`: it tests
  `a <= b` once, then stops after the body for `b`, so `0..=255` over u8
  and `x..=i64::MAX` run without wrapping; `a > b` is empty. In slicing,
  `a[i..=j]` checks `j < len` (so `j + 1` can't overflow) and `i <= j + 1`;
  the panics say `inclusive range`.
- Labels, as in Rust: `'outer: for ...`, `'l: while ...`, `'l: loop ...`;
  `break 'outer`, `continue 'outer` and `break 'outer VALUE` (a labelled
  `loop`). The lexer reads `'` and a name as a label unless a `'`
  follows (`'a'` is a character). Leaving several scopes runs each one's
  deferred statements, innermost first, and turns interrupts back on for
  each `critical` block left. An unknown label, one of a loop that isn't
  around the `break`, one used from inside a deferred statement (`can't
  leave a deferred statement`), and a label already used by an enclosing
  loop are errors; a label on a block is a syntax error.

Tests: tests/run/equality.kl, equality_shared.kl, const_lengths.kl,
const_chain.kl, loop_values.kl, loop_value_types.kl, labels.kl,
labels_critical.kl (with `every`: interrupts must come back on),
inclusive_ranges.kl and three inclusive-slice panics;
tests/fail/equality_errors.kl, const_errors.kl, loop_errors.kl,
review_constants.kl, wait_equal_critical.kl. All run
on x86_64 at -O0 and -O2, are built for the board's Linux, and run bare
metal on the klausscc emulator.

Reviewed by an independent Opus agent, which ran a reproducer for each
finding: no blocker or major findings. Six minor ones are fixed, with
regression tests: klc overflowing its stack on a constant evaluated (for a
struct field's length) before the check for a struct containing itself,
and on a chain of 1500+ constants; `wait until` on `==` of a shared array
polling (and missing the `critical` error); a second, empty error for a
constant that uses a failed one; one mistake reported once per length
that meets it, and `.len` of a valid constant refused outside structs; a
literal `break` not taking a later `break`'s type. Two nits are fixed too
(an `{error}` type in a message; the label message inside `defer`). The
last nit isn't new: `s == grow(&s)`, where the call grows the String `s`,
compares the old, freed buffer, as passing `s` and `grow(&s)` to a
function already does (README "Growing moves the elements").

### Read-only views

`*const T` and `[]const T` (after the four gaps above, 2026-11-22) close
the direct ways to change `let` data: before them, a slice of a `let`
array was a writable `[]T` (what remained, a copied `[dyn]`/String
handle, became a move in D: "Where read-only stopped" below). Const is checked by the compiler only; the generated
code is the same.

- **Types.** `*const T` and `[]const T` go wherever a view can (since D:
  parameters, results, locals, function types; not fields or elements). `const` is a keyword (a Rust-style `const X = 1;` is
  an error that points to `let`).
- **Conversions.** `*T` to `*const T` and `[]T` to `[]const T` in
  arguments, results, assignments, `==` and `!=` (and `if`/`match`
  branches and `break` values join to the read-only type). Function types
  match exactly, and nothing converts back (`as` makes and, in `unsafe`,
  unmakes raw pointers only).
- **Writable places.** Rooted in a `var`, or reached through a `*T` or
  `[]T`, or an element of a writable `[dyn]T` or String. **Read-only:**
  rooted in a `let`, a parameter, a loop variable or a pattern's name, or
  reached through a `*const T` or `[]const T`, or a `str`'s bytes. What
  counts is the constness of the view value, not the variable holding it
  (`let s: []u8 = buf;` writes through `s`); arrays and structs, which are
  inline, follow their variable.
- **`[dyn]T` and String.** Before, the elements of a `let` `[dyn]` array
  or String could be assigned (`xs[0] = 1`), though `append(&xs, ...)` was
  refused (`&` of a `let` was an error). Now their elements follow the
  variable: those of a `let` or a parameter are read-only and their slices
  are `[]const T`, and so are those of a temporary handle (a call's
  result, an `if` or `match` value, which may be a copy of a read-only
  one). `free` of a `[dyn]` array or String held in read-only data
  (`free(*s)`, `free(s.xs)` through a `*const`, a field of a `let`) is an
  error; a plain `let` variable may still be freed, and a `*T` or `[]T`
  is freed by what its own type says (it writes, so it may free).
- **Where read-only stopped.** It held for the direct paths: the variable,
  its fields and elements, `&`, slices, and views made from them; copying
  a `[dyn]` or String handle out of read-only data into a `var` gave write
  access to the same elements. Since D such a copy is a move (out of a
  `let` it leaves the `let` empty, and through a `*const` it is an error).
- **`&place`** gives a `*T` on a writable place and a `*const T` on a
  read-only one (`&x` of a `let` was an error). Temporaries, registers and
  `shared` variables are still errors.
- **Slicing** read-only data, or a `[]const T`, gives a `[]const T`. `str`
  stays its own type.
- **Errors**: writing through a read-only place (`=`, `op=`, `*p =`,
  `p.f =`, `xs[i] =`), `append` through a `*const`, `free` of a `*const T`
  or `[]const T` (a view doesn't own its memory), and `alloc([]const T, n)`.
  A read-only view passed where a writable one is needed says why it is
  read-only and what to change:
  ```
  error: a slice of a `let` array is read-only, but `sum` takes a writable slice: expected []i64, found []const i64
  note: `nums` is declared with `let` here
    = note: if `sum` doesn't write to `xs`, declare its parameter `xs: []const i64`; otherwise declare `nums` with `var`
  ```
- **Style:** a function that only reads takes `[]const T` or `*const T`.
- Tests: run/const_views, fail/readonly_errors, fail/const_syntax_errors,
  and the guide's chapter 5 and 6 examples. Nine existing test programs
  and two guide examples passed `let` slices to `[]T` parameters that only
  read; those parameters are now `[]const T`.

### Ownership and borrowing (D)

Milestone D (2026-11-22; KL_LANGUAGE_PLAN.md §9 has the design and every
refinement): compile-time memory safety with no lifetime annotations. A
program with no `unsafe` block can't use or free an owner after it moved
or was freed, free twice, keep a view past what it views (a local, a
frame, elements moved by growth, freed or replaced memory), or write
through a view while another view of the same place is live. Leaks stay a
run-time matter (`--leak-check`), as do null and bounds.

- **Owners** move: `box T` and `box []T` (from `alloc`), `[dyn]T`,
  String, and structs, enums and arrays holding one. `let`, assignment,
  arguments, results, literals and `free` move them; the source is empty
  until assigned again. Moves are followed per path (fields, what a box
  owned by a local holds), through branches and loops (maybe-moved is an
  error), and `defer` (a deferred use makes a later move an error). No
  moves out of an element, a view's target or a global: `take(&x)` (moves
  out, leaves the empty value), `swap(&a, &b)`, `clone(x)` (deep copy,
  generated per type). What a box holds is as writable as the place
  holding the box.
- **Views** (`*T`, `*const T`, `[]T`, `[]const T`, `str`) live only in
  parameters, locals and temporaries: not in fields, enum values,
  elements, globals or pointer targets. A `str` stored anywhere else must
  be static (a literal, a constant, or read from such a place), worked out
  per local for the whole function; `&` of a str local is an error. An
  owner lends a view where one is expected (`box T` as `*T`, `[dyn]T` and
  `box []T` as `[]T`, String as `str`), at each branch of an `if`/`match`
  value.
- **Borrows.** Each view holds loans (a path from a local, a global, a
  temporary or what a view parameter points to; views made from views get
  child loans) and is live until its last use (NLL). An access conflicts
  with a live loan of an overlapping path that it doesn't go through:
  anything while a writable loan is live, a write while a read-only one
  is. Sibling fields don't conflict, elements of one array do. Two-phase
  call arguments (`append(&xs, xs.len)` is fine; `f(&x, &x)` and
  `append(&s, s)` aren't). A view of a global's heap memory can't be live
  across a call of a Kl function. `for` over an owner views it for the
  loop.
- **The one-input rule.** A function (or `fn` type) returns a view only
  when exactly one parameter is a view it could view (for a function:
  one whose target type holds the result's target type) (the result carries that argument's
  loans and str staticness), or a static str with none; the body's
  returned views must come from that parameter.
- **`match`** moves owner values out of an owned place; through a view, an
  index or a global it binds views of them (a box's value as `*T`, a
  `[dyn]`'s elements as `[]T`, a String as `str`, an aggregate holding
  owners as `*T` to it). A guard can't move a binding.
- **`unsafe { }` and raw pointers.** `*raw T` and `[]raw T` are untracked
  and may be stored anywhere; `x as *raw T` (from any view or owner) is
  safe; following one, converting it back (`r as *const T`, `r as box T`)
  and `free` need `unsafe`, inside which everything else is checked as
  usual. `--checked` still checks such code at run time.
- **How.** klk/holders.kl (static strs), klk/graph.kl (a control flow graph
  per function from the typed tree, with deferred statements at every way
  out of their block), klk/moves.kl (the move dataflow), klk/loans.kl (loans, liveness,
  conflicts, the one-input rule's body check). Messages point at the use,
  the move or the loan, and where the view is used later, with a help line.
  The IR of programs whose source didn't change is byte-identical.
- **What changed in the corpus:** heap nodes are boxes owned by their
  parent; view fields became indexes; views kept across growth became
  indexes; the run-time checked tests became `unsafe` programs (and their
  safe versions tests/fail cases). Tests: tests/fail/{view_storage,
  static_str, box_errors, free_views, moves, owner_rules, views,
  call_views, one_input, one_input_body, unsafe_errors,
  unsafe_checked}.kl; tests/run/{implicit_borrows, moves, views, reborrow,
  unsafe_list}.kl; the guide's chapter 6, "Ownership and borrowing".

### Modules (M)

One file is one module, named after the file (`shapes.kl` is `shapes`);
the program's file, the one given to klc, is the root. The guide's chapter
13 is the manual.

```
// shapes.kl                                  // main.kl
pub struct Rect { pub w: i64, pub h: i64 }    use shapes;
pub enum Kind { Tall, Wide }                  use shapes.{area};
pub let MAX: i64 = 100;
                                              fn main() {
pub fn area(r: *const Rect) -> i64 {              let r = shapes.Rect { w: 3, h: 4 };
    mul(r.w, r.h)                                 print(area(&r), shapes.area(&r), "\n");
}                                                 match shapes.Kind.Wide {
                                                      shapes.Kind.Tall => {}
fn mul(a: i64, b: i64) -> i64 { a * b }               shapes.Kind.Wide => {}
                                                  }
                                              }
```

- **Finding modules**: `use NAME;` takes NAME.kl in the directory of the
  file that says it, else klc's built-in library lib/NAME.kl (a built-in
  library finds only built-in ones); both is an error naming both. `use
  geo.shapes;` takes geo/shapes.kl from there (its items are `shapes.x`),
  `use super.util;` util.kl one folder up, and `as` gives a module another
  name in the file; none of these ever finds a library. Modules
  may use modules, not in a cycle (the error names it); each is read and
  compiled once, however many use it, so its globals exist once. `klc
  build main.kl` reads every module it reaches: a program is still
  compiled whole, with the same commands and toolchain.
- **Visibility**: items are private unless `pub`: `fn`, `struct`, `enum`,
  top-level `let`, `var`, `shared var` (Kl has no type aliases), and each
  field of a struct or union (PF3, 2026-12-24): only its module names a
  private field, in an access, a literal, a pattern or `offset_of`, so only
  it writes a literal of such a struct. A pub enum's variants and values are
  all visible, and a pub item can't show a
  private type of its module (in a pub function's parameters or result, a
  pub struct's `pub` fields, a pub enum's values, a pub global's type). A
  module's own items are visible in it unqualified; it can't see the
  program's items. A module can't take a built-in's name (`print`,
  `i64`, ...), as the program can't.
- **Names**: another module's items are `m.f(...)`, `m.CONST`, `m.Type` in
  every type position (parameters, fields, `alloc(m.Type)`, `[]m.Type`),
  `m.Type { ... }` literals, and `m.Enum.Variant` in values and patterns.
  `use m.{a, b};` brings those pub names in unqualified too; no globs.
- **Devices are global**: a device and its interrupt sources, declared in
  any module, are visible everywhere unqualified, so `use board;` works as
  it always has. Nothing else may take a device's name.
- **Root only**: `fn main`, `interrupt` handlers and `every`.
- **Errors**, each with notes: a module name that is also a name `use
  m.{x}` brings in; a module file that can't be read (not UTF-8, no
  permission: not a reason to take a built-in library of that name); one
  file under two names (a link); a private item used from outside (a note at
  the item and `= help: ... add pub`), an unknown module or item (a device
  written `board.Seg7`; a module's item not brought in; the program's item
  from a module), a cycle, a file next to the program with a built-in
  library's name, a module name that clashes with a local, function,
  global, type or device, and a name brought in that clashes with the
  file's own item, a device's or another module's.
- **In the compiled program**: the program's items keep their names, so
  the IR of a program of one file is as before. A module's item is named by
  its key, `module.name`: messages say `shapes.Rect`, the IR has
  `%struct.shapes.Rect`, `@kl.g.shapes.MAX` and the function
  `@"kl.shapes::area"` (quoted, so no module's name can meet klc's own
  `kl.g.`, `kl.rt.` names), and the debug information names the function
  `shapes.area` (no linkage name), which is what lldb's `bt` and
  `breakpoint set --name` use. A panic in a module gives its file.
- **How**: klk/modules.kl loads the files, klk/merge.kl merges their items into one
  syntax tree under their keys, checks `use` lists and every qualified
  name (`m.x` is rewritten to the name `m.x`), and leaves the unqualified
  names, which locals can shadow, to the checker, which asks
  `Modules::key` what a name means in the module it is written in.
  The ownership and borrow checks see one program, so a module's functions
  are treated exactly as the program's own.
- Tests: tests/run/{modules, modules_checked, modules_every}/ (a directory
  with a main.kl is one program), tests/fail/modules_*, tests/debug/modules
  (lldb), tests/lsp/mods, and the guide's chapter 13.

### C interop (F)

Kl calls C and C calls Kl. The guide's chapter 16 is the manual.

```
// main.kl                                   // helpers.c
use c;                                       #include <stdint.h>
                                             struct Point { int32_t x, y; };
struct Point { x: i32, y: i32 }              int64_t kl_area(struct Point p);
extern fn strlen(s: *const u8) -> u64;
extern fn scale(p: Point, k: i32) -> Point;  struct Point scale(struct Point p, int32_t k)
extern fn area_of(p: *const Point) -> i64;   { p.x *= k; p.y *= k; return p; }
export fn kl_area(p: Point) -> i64 {
    p.x as i64 * p.y as i64                  int64_t area_of(const struct Point *p)
}                                            { return kl_area(*p); }

fn main() {                                  // klc run main.kl helpers.c
    let s = c.string("hi");
    defer free(s);
    let p = unsafe { scale(Point { x: 2, y: 3 }, 10) };
    print(unsafe { strlen(c.ptr(s)) }, " ", unsafe { area_of(&p) }, "\n");
}
```

- **`extern fn name(params) -> R;`** declares a C function: no body, called
  under its plain C symbol with the target's C calling convention. Every
  call needs `unsafe` (the compiler can't check what C does with
  pointers). It is no function value. `pub extern fn` in a module exports
  the declaration; the C name is never qualified (`c.strlen` calls
  `strlen`).
- **`export fn name(...) { ... }`** is a Kl function with a C wrapper of
  its plain name, so C can call it (Kl calls the Kl function directly, as
  any other). C should call it only from within a call Kl made, on the
  program's thread.
- **C names** are global: one function per name in the program (the same
  C function may be declared in several modules with the same C types:
  pointers of any kind to one type are one C type); not `main`, nor a name
  klc's runtime uses (its `kl_` functions, `memcmp`); an extern and an
  export of one name is an error; an `export fn` can't take the name of a
  C library function the runtime calls (cabi.rs `RUNTIME_LIBC`: klrt.c's
  undefined symbols, checked by tests/suite.rs, and memcpy, memmove, memset), nor of
  one clang calls for klc's code (`bcmp`, `__sync_*`): those calls would reach it. Declarations of one C
  function agree when their calls pass the same: a raw pointer is any
  pointer, a 64-bit integer either signedness, an enum its tag. A module's
  `extern fn` may take a built-in function's name (called only qualified,
  from other modules): `c.free` is C's free; in its own module a plain
  call of that name is an error.
- **Types that cross** (klk/cabi.kl): `i8`..`u64` as
  `int8_t`..`uint64_t`, `bool` as C's `bool`, a C-like enum as its tag's
  integer, `*T`/`*const T` when T crosses, `*raw T` for any T (opaque to C),
  and structs whose fields all cross (arrays inside them too). The others
  are errors whose help says what to use: `str` (`*const u8` from
  `c.string`, or a pointer and a length), slices (a pointer and a length),
  `[dyn]T`, String, `box` (a view, or a raw pointer), tagged unions (a
  C-like enum or a struct), `fn` values (C calls an `export fn` by name),
  arrays by value (a pointer), size-0 structs.
- **Layout guarantee**: a struct is laid out as LLVM lays out its
  `%struct` under the target's data layout, which is clang's layout of the
  C struct with the same fields: in order, naturally aligned, padded at the
  end to its alignment. tests/run/ffi_layout has C measure Kl's sizes and
  offsets on Kl's own values, on all three targets.
- **The C ABI** (klk/cabi.kl, from clang's own lowering; `klc --emit-ll`
  shows the declarations): narrow integers are `signext`/`zeroext` (bool
  `zeroext`; KlaussCPU sign-extends every 32-bit one). x86_64: a struct up
  to 16 bytes goes in one or two integer registers (as `iN` parts), or
  whole on the stack (`byval`) when the registers left can't hold it (an
  `sret` pointer takes one); bigger ones `byval`, returned through `sret`.
  KlaussCPU (Linux and bare metal): up to 8 bytes one `iN`, up to 16
  `[2 x i64]`, bigger ones by a pointer to a copy the caller makes, and
  `sret`. tests/run/ffi_abi passes every size and shape both ways.
- **Ownership**: an extern call is checked as a Kl call of its signature:
  view arguments are borrowed for the call (two of one place, one
  writable, is an error), a view result follows the one-input rule, and no
  view of a global owner may be live across it, since C may call back an
  `export fn`. For the handler rules (no heap in a handler, `shared`
  variables), a call of an extern calls every `export fn` (check.rs
  `contexts`). An extern's writable view result needs a writable view
  parameter (a Kl function's body couldn't make one; an extern has no
  body to check). C must keep to Kl's side: a view is valid during the call
  only, and memory goes back to whoever allocated it.
- **Raw pointers for C's memory**: `p[a..b]` of a `*raw T` (in `unsafe`)
  is the `[]raw T` of its elements a to b (0 <= a <= b is checked, and a
  null `p` only when empty), and `p as *raw U` changes a raw pointer's
  type, safely. Slicing *through* a raw pointer (`(*raw [N]T)[..]`) needs
  `unsafe` now; it didn't before (a hole closed by F).
- **The library `c`** (lib/c.kl): `c.string(s) -> box []u8` (a copy with a
  NUL), `c.ptr(b) -> *const u8` (its first byte; panics without the NUL),
  `unsafe fn c.str(p) -> str` (a C string as a view, through strlen: the
  caller makes sure of the NUL), `c.str_in(b) -> str` (safe: up to the
  first NUL within `b`), `c.malloc`, `c.free` (C's heap).
- **`unsafe fn`** (added after F's review, since a safe `c.str` let safe
  code read past any object): `[pub] unsafe fn f(...) { }` may be called
  only from `unsafe` code (a block or another `unsafe fn`), its body is
  `unsafe` code, and it is no function value; not with `extern` or
  `export`, and `main` can't be one. tests/run/unsafe_fn,
  tests/fail/unsafe_fn.kl.
- **The build**: `klc build|run main.kl a.c ... -l NAME` (or `-lNAME`)
  compiles each C file on its own with the target's clang (the host clang
  and glibc; klausscpu-runtime's klausscpu-clang wrapper and the board's
  musl sysroot; the board's own clang under klc on the board; klausscpu-llvm's
  clang with picolibc's headers for bare metal) at the program's `-O` level
  (and `-g`), and links the objects and libraries (bare metal: `-L`
  picolibc-install/lib before libc.a, so `-l m` is picolibc's libm; the
  bare-metal kit has libm.a). `--emit-ll` writes the IR alone. A missing
  C file is klc's error; a C error is clang's.
- **Checked builds**: memory klc didn't allocate (C's heap, data, strings)
  is foreign, and its accesses aren't checked (the build can't know C's
  blocks); a dead stack frame (C's too) is still caught, and a pointer C
  hands back into Kl's heap is checked as always. Kl's `free` of C's
  memory panics. C code isn't instrumented.
- **Debug information**: `-g` builds the C files with `-g` too; an
  `export fn`'s wrapper has an artificial subprogram, so lldb's `bt` shows
  the Kl function, its wrapper, the C caller and Kl's `main`
  (tests/debug/ffi).
- **Not in F**: varargs, C globals, a Kl library without `main`, C
  unions and bitfields (all added by milestone Q2: "Quick wins 2" below),
  `noreturn`, C calling Kl through function values.
- Tests: tests/run/ffi_abi, ffi_abi_fit (structs that just fill the
  registers left), ffi_ext (a dropped signext/zeroext shows), ffi_layout,
  ffi_memory, ffi_same_c, ffi_checked*, raw_slice_*, unsafe_fn;
  tests/fail/ffi_*, raw_slices, unsafe_fn, unsafe_main; tests/debug/ffi;
  the language server's session; `c_files_cli`, `board_host` and
  `runtime_symbols_reserved` in tests/suite.rs; the guide's chapter 16. A test's `// c: FILE.c` lines name its C files.

### Methods (R)

A struct or enum gets functions of its own in `impl` blocks. The guide's
chapter 8 is the manual.

```
struct Point { x: i32, y: i32 }

impl Point {
    fn new(x: i32, y: i32) -> Self { Self { x: x, y: y } }   // Point.new(1, 2)
    fn len(self) -> i32 { self.x + self.y }                   // p.len()
    fn move_by(var self, dx: i32) { self.x += dx; }          // p.move_by(3)
    fn into_x(self: Self) -> i32 { self.x }                  // p.into_x(): takes p
}
```

- **Syntax**: `impl Name { [pub] [unsafe] fn ... }` (`impl` is a word only
  before a name), for a struct or enum of the same module; several blocks
  per type. A function without a receiver is an *associated function*,
  called `Point.new(...)`. `Self` is the type inside the block (types,
  struct literals, `Self.new(...)`); `self` is only a receiver.
- **Receivers**: `self` is a `*const Self`, `var self` a `*Self`, `self:
  Self` the value. `p.f(args)` passes what the explicit call would:
  `Point.f(&p, args)` for `self` and `var self` (a `let` p is read-only, so
  `var self` needs a `var`), `Point.f(p, args)` for `self: Self` (a copy,
  or a move of an owner). On a view `q`, `q` itself (and `*q` for `self:
  Self`; a `var self` method needs a writable view); a box (or a `*box T`)
  lends its value; a raw pointer only in `unsafe` (`*r` for `self: Self`);
  a temporary (`Point.new(1, 2).len()`, chains, a register field) is kept
  in a hidden local for a `self` call. `var self` needs a place, as `&`
  does: on a temporary or a register field it is an error (the change
  would be lost), and so is viewing an `if`/`match`/block value that owns
  memory (it would move the owner into the temporary).
- **The checks**: the receiver is an ordinary argument, so the ownership
  and borrow checks see exactly the explicit call: the one-input rule (a
  method may return a view of its receiver), loans and two-phase borrows
  (`s.push(s.len())`), moves by `self: Self`, a view of a global owner
  lent across the call (`G.count()` is an error, as `Bag.count(&G)` is).
- **Values**: `Point.len` is a function value, `fn(*const Point) -> i32`;
  `Point.len(&p)` calls with every argument; `p.len` without `()` is an
  error with a hint. An `unsafe fn` method follows the `unsafe fn` rules
  (called in `unsafe` only, no function value).
- **Modules**: a method is private to its module unless `pub`; another
  module writes `geo.Point.new(...)` and `p.norm1()`. A pub method of a pub
  type can't show a private type of its module; a private type's methods
  may be pub. lib/random.kl's `Rng` has `next`, `below` and `range`
  methods and `Rng.seed(n)`, lib/text.kl's `Split` `next` and `next_word`
  and `Split.new(sep)`: the modules' functions, under the type.
- **Errors**: `impl` of a built-in type, a device, another module's type or
  an unknown one; two functions of one name in a type; a method named like
  a field (struct) or a variant (enum); `extern`/`export` methods; receivers
  other than the three, or not first; `self` outside a method; `Self`
  outside `impl`; `self` or `Self` as any other name; `var self` on
  read-only data or a temporary; an associated function
  called on a value; private methods from outside; no such method (the
  note lists the type's methods and fields).
- **What `x.y` means**, in order: a used module's item; a field or method
  of local `x`; a variant or function of enum `x`; a function of struct
  `x`; a register of device `x`; a field or method of global `x`; else a
  field or method of the expression's value. In a call, a method if `y` is
  one, else the function value in field `y`.
- **In the compiled program**: a method is a function keyed `Point::len`
  (`geo.Point::len` in module `geo`), whose symbol is `@"kl::Point.len"`
  (`@"kl.geo::Point.len"`): an empty module name for the program's, so no
  type's name can meet klc's own `kl.g.` names. Messages, the debug
  information (no linkage name) and lldb call it `Point.len`:
  `bt` shows it so and `b Point.len` stops in it. Only the methods some
  function (or a top-level value) refers to are lowered, so the IR of a
  program that uses no methods, including the libraries' methods, is as
  before.
- **The language server**: completion after `p.` lists the fields and the
  methods `p` may call, after `Point.` (and `geo.Point.`) the associated
  functions; hover shows `fn Point.len(self) -> i32` and the doc comment;
  definition and references work from calls; the outline lists `Point.len`.
- Tests: tests/run/methods, methods_owners, methods_borrow_ok,
  methods_modules/, library_methods; tests/fail/methods_syntax,
  methods_decl, methods_calls, methods_borrows, methods_private/;
  tests/debug/methods (lldb); tests/lsp/methods; the guide's chapter 8.

### Option and Result (O)

`Option<T>` and `Result<T, E>` are built-in generic enums, with their
variants written bare. The guide's chapter 9 is the manual.

```
use text;

fn half(n: i64) -> Option<i64> {
    if n % 2 == 0 { Some(n / 2) } else { None }
}

fn sum(line: str) -> Result<i64, text.ParseError> {
    var words = text.split(' ');
    var total = 0;
    while let Some(w) = words.next_word(line) {
        total += text.parse_int(w)?;          // an Err returns at once
    }
    Ok(total)
}

fn main() {
    let Some(h) = half(8) else { return; };
    if let Ok(n) = sum("1 2 0x10") { print(h + n, "\n"); }
    print(half(3).unwrap_or(-1), " ", sum("1 x").is_err(), "\n");
}
```

- **Types**: `Option<T>` is `Some(T)` or `None`, `Result<T, E>` is `Ok(T)`
  or `Err(E)`; T and E any value type. Each instantiation is a tagged union
  of its own (tag u8; `None` and `Ok` are tag 0, so zeroed memory is
  `None`), with `match`, exhaustiveness and `==` as for any tagged union.
  No generics of one's own.
- **Variants written bare**, typed by the context: `Some(x)` alone is an
  `Option` of x's type; `None`, `Ok(x)` and `Err(e)` take the type of a
  declared variable, a parameter, the result, a field, the other branch of
  an `if`/`match` or the other side of `==`; without one, an error with a
  help. `Some`, `None`, `Ok`, `Err` name no function, type, global or local.
- **`if let P = e { } else { }`**, **`while let P = e { }`** and **`let P =
  e else { ... };`** (the `else` block must diverge; with `var` the names
  are variables), with `match`'s patterns (`Some(x)`, `Err(e)`,
  `Shape.Rect(w, h)`, ...); patterns don't nest.
- **`e?`**: the value in `Some`/`Ok`; on `None` the function returns `None`,
  on `Err(e)` it returns `Err(e)` (the same error type; since milestone I a
  differing one is converted with `From`, `Err(E2.from(e))`). Its
  deferred statements run. Only in a function returning an `Option` (for an
  `Option`) or a `Result` (for a `Result`); not in a `defer` or a guard.
- **Methods**: `is_some`, `is_none`, `is_ok`, `is_err` (`self`); `unwrap`,
  `expect(msg)`, `unwrap_or(default)`, `unwrap_err` (`self: Self`).
  `unwrap` panics with "called `unwrap` on `None`" (or "on an `Err`
  value") at the call; `unwrap_or`'s default is evaluated only when needed.
- **Ownership**: an `Option` or `Result` holding an owner is an owner (it
  moves; `match`, `?`, `unwrap` and let-else move the owner out of it;
  `take(&o)` leaves `None`; `[None; n]` repeats); one holding a view is a
  view (second-class: no field, element, global, box or pointer; the
  one-input rule counts it; what comes out of it carries its loans). Not
  both in one `Result`. `clone` of one holding a view is an error, as for a
  view; a str taken out of an `Option<str>` isn't static.
- **Also**: `wait change REG within T ms` without `else` gives an
  `Option`; a top-level variable may start as `None` (any variant without
  values is a constant); they can't cross to C; `print` doesn't show them
  yet. lib/text.kl's `parse_int` returns `Result<i64, ParseError>`, `find`,
  `find_char` `Option<i64>`, the split's `next`/`next_word` `Option<str>`;
  lib/uart.kl's `try_getc` `Option<u8>`.
- **In the compiled program**: the IR names an instantiation
  `%"enum.Option<i64>"`, the debug information `Option<i64>`, and lldb (the
  tagged-union formatter of kl_lldb.py) shows `Some(3)`, `None`,
  `Ok(42)`, `Err(Bad)`. Everything is lowered as the existing forms
  (`match`, `loop`, `return`), so a program without them has the same IR.
- **The language server**: hover shows `Option<i64>` and the built-ins'
  documentation; completion offers `Some`, `None`, `Ok`, `Err`, `Option`,
  `Result`, and the methods after `o.`.
- Tests: tests/run/option, result, option_views, option_owners,
  let_patterns, option_modules/, option_unwrap_none, option_expect,
  result_unwrap_err, result_unwrap_ok; tests/hw/wait_option;
  tests/fail/option_*, ffi_option; tests/debug/option (lldb); tests/lsp
  (`option`); the guide's chapter 9.

### The os module (S)

`use os;` gives a program under Linux or macOS (every target but klausscpu-none) its
surroundings; on bare metal `use os;` is an error that points to `uart`.
The guide's chapter 14 is the manual.

```
use os;
use text;

fn main() -> Result<(), os.Error> {
    let args = os.args();                       // []const str: name, then the arguments
    if args.len != 3 {
        os.eprint("usage: ", args[0], " WORD FILE\n");
        os.exit(2);                             // -> !: never returns
    }
    var f = os.open(args[2])?;                  // an Err ends main: "error: ...", status 1
    defer f.close();
    var line: String = [];
    defer free(line);
    while f.read_line(&line)? {
        if text.contains(line, args[1]) { print(line, "\n"); }
    }
    Ok(())
}
```

- **The program**: `os.args() -> []const str` (static strs; argv, kept by
  the runtime: main passes argc/argv when the program uses `os`);
  `os.getenv(name) -> Option<str>`; `os.exit(code) -> !` (0 to 255, else a
  panic; flushes `print`, the leak report runs, `defer`s don't); `os.now_ms() -> u64` (monotonic)
  and `os.sleep_ms(ms)` (resumed after a signal).
- **Standard streams**: `os.read_line(&line) -> bool` (replaces the
  String's text with the next line without "\n" or "\r\n"; false at the end),
  `os.read_all() -> String`; both flush `print` first. `os.eprint(...)`
  is `print` to stderr, a built-in of the module (`use os.{eprint}` works);
  stdout is flushed before each write, so the order holds in one file.
- **Files**: `os.open`, `os.create`, `os.append_to` give
  `Result<os.File, os.Error>`; `f.read(buf) -> Result<u64, Error>` (0 at
  the end; bytes `read_line` read ahead first), `f.write(bytes) ->
  Result<(), Error>` (all of it: partial writes and EINTR), `f.read_line(&line)
  -> Result<bool, Error>` (64 KiB read ahead), `f.close()`. A File owns its
  read-ahead buffer, so it is an owner: it moves, `close(self: Self)` takes
  it (use after close is a compile error), `clone` of one is refused, and
  `--leak-check` reports files still open. The empty File (`take(&f)`,
  `alloc`) is a closed one: its methods give EBADF. A path with a NUL byte
  is refused (EINVAL). `os.read_file(path) ->
  Result<String, Error>`, `os.write_file(path, bytes)`, `os.remove(path)`,
  `os.exists(path)`.
- **Errors**: `os.Error` is errno: `e.code()`, `e.message()` (a static
  str), `e.kind()`, an `os.ErrorKind` (`NotFound`, `PermissionDenied`,
  `AlreadyExists`, `Other`).
- **`fn main() -> Result<(), E>`** (any target): on `Err(e)` it prints
  `error: ` and e on stderr (an os.Error's message; since P any other
  error as `print` prints it, an owner then freed) and exits with
  status 1.
- **The unit type `()`**: a function without `-> T` returns `()` (the same
  type; `-> ()` may be written), `()` is its value, `Result<(), E>`,
  `Ok(())` as a value and a pattern, `?` on one, locals and `==`. Never
  stored or passed (no field, element, pointer target, parameter or global
  of it), so it costs nothing; it doesn't cross to C. **`-> !`** marks a
  function that never returns (os.exit, an `extern fn abort() -> !`): its
  body must diverge, and nothing after a call of it runs (the ownership
  checker knows); an extern one that returns all the same traps.
- **Bytes and str**: a str, or a String's text, goes where a `[]const u8`
  is expected (`f.write("hi\n")`); `bytes as str` views bytes as a str,
  borrowing them read-only as the slice did.
- **`klc run FILE.kl -- ARGS`** passes arguments.
- **Under the hood**: lib/os.kl is Kl over the C library (`extern fn read`,
  `write`, `close`, `unlink`, `access`); runtime/klrt.c adds only the `kl_os_`
  functions Kl can't write (argv, `open` (variadic), exit through the runtime, a
  static strerror, the open-file count) or that systems do differently (errno,
  the clock, sleeping), which only the os module may declare.
- Tests: tests/run/os_*, main_result_*, unit, bytes_str, extern_never;
  tests/fail/os_*, main_result_*, unit_errors, bytes_str*; tests/lsp
  (`os_module`); tests/debug/option (`Ok(())`); the suite's `// args:`,
  `// env:`, `// stdin:`, `// merged:` lines (and tests/board.sh's
  check.sh); the guide's chapter 14.

### Printing any value, assert and tests (P)

`print`, `os.eprint` and `format` take any value; `assert`, `assert_eq`
and `assert_ne` check; `test fn` declares a test and `klc test` runs them.
The guide's chapters 5 (printing) and 12 (testing) are the manual.

```
struct Point { x: i32, y: i32 }
enum Shape { Dot, Circle(i64) }

fn main() {
    let p = Point { x: 1, y: -2 };
    print(p, " ", [p, p], " ", Shape.Circle(3), " ", Some("a"), "\n");
    // Point { x: 1, y: -2 } [Point { x: 1, y: -2 }, Point { x: 1, y: -2 }] Shape.Circle(3) Some("a")
    let s = format("at ", p);             // a String
    assert_eq(s, "at Point { x: 1, y: -2 }");
    free(s);
}

test fn circles_differ() {
    assert_ne(Shape.Circle(1), Shape.Circle(2));
}
```

- **The format**: a struct `Point { x: 1, y: 2 }` (its name without its
  module; `Empty {}`), arrays, slices and `[dyn]` `[1, 2, 3]`, a tagged
  union's variant `Shape.Circle(3)` or `Shape.Dot`, `Option`/`Result`
  written bare (`Some(3)`, `None`, `Ok(())`, `Err(NotFound)`), C-like enums
  by name as before (`Red`), `()`, a view or box as what it points to (or
  `null`), a raw pointer as its address (`0x1f00`, a raw slice `0x1f00
  (len 3)`), a function value as its type (`<fn(i64) -> i64>`, or `null`),
  an `os.Error` as its message (inside a value `os.Error("No such file or
  directory")`).
  Strings at the top of a `print` are written as they are; inside a value
  quoted, with `\"`, `\\`, `\n`, `\t`, `\r` and `\xNN` for other control
  bytes (UTF-8 passes through).
- **Cost**: integers, bools, strings and C-like enums at the top of a
  `print` are lowered as before (the IR of programs printing only those is
  unchanged); any other type gets a printing function, generated once per
  type and only if something prints it, writing to a sink: stdout or
  stderr through the runtime's output (no heap: handlers may print any
  value) or a String. `format(...)` returns a new String (it allocates, so
  not in handlers); `append` to a String takes any value too.
- **`assert(c)`, `assert(c, msg)`**: panic with `assertion failed: C` (C
  as written in the source) or `msg`. **`assert_eq(a, b)`, `assert_ne(a,
  b)`**: compare with `==` and panic with `assertion failed: left ==
  right` (or `!=`) and the two values on the next lines (`  left: ...`,
  ` right: ...`, strings quoted). Each side is evaluated once and nothing
  moves. Every target; in handlers too.
- **`unwrap`, `expect`, `unwrap_err`** on a `Result` print the other value
  in their panic: ``called `unwrap` on an `Err` value: NotFound``,
  `reading the config: NotFound`.
- **`test fn NAME() { }`** (or `-> Result<(), E>`), in the program's file
  or any of its modules: checked in every build (types, ownership,
  borrows), built only by `klc test`; nothing can call it or take it as a
  value. A module's tests are named `module.NAME`. klc's own libraries'
  tests (lib/text.kl and others) run only with `klc test lib/NAME.kl`.
- **`klc test FILE.kl`** builds a test program (no `main` needed; one that
  is there isn't run) and runs each test in a process of its own
  (`KLC_TEST=N` names it), or for `--target klausscpu-none` in a klausscc
  emulator run of its own (the number typed on the UART). It prints `ok
  NAME` or `FAIL  NAME (FILE:LINE:COL: MESSAGE)` per test, a long
  message's other lines and the test's output under it, then `N passed, M
  failed`; the exit status is 0 only if all passed. A test fails on a
  panic, an `Err`, its time limit, or ending the program before its end
  (`os.exit`, any status: the test program writes a line when a test
  returns, which `klc test` requires and hides); with `--leak-check` or
  `--checked` also on a leak. A test's process group is stopped when it
  ends. Options: `--filter TEXT` (`--exact`; matching no test is a
  failure), `--timeout SECONDS` (default 10), `--checked`, `-O`, `-g`, C
  files, `-- ARGS` (each test's arguments). The target is this machine's
  (x86_64-linux on the PC, the board's Linux on the board, arm64-macos on a Mac) or bare metal.
- **VS Code** 0.3.0: "Kl: Run tests", a "Run test" code lens above each
  `test fn`, failures in the Problems view (`$kl-test`).
- Tests: tests/run/print_*, assert_*, unwrap_err_*, checked_print_freed,
  main_result_struct; tests/fail/print_errors, format_handler,
  test_fn_errors; tests/klctest (suite.rs `klc_test_cli`); the libraries'
  own tests (`library_tests`); tests/lsp (`testing`); the guide's chapter
  15 (```` ```kl test=NAME.kl ```` blocks run `klc test`).

### Quick wins (Q)

Milestone Q (the plan's §20; the guide's chapters 2, 3, 5, 6, 7, 19 and
22):

```
struct Point { x: i64, y: i64 }
enum Color: u8 { Red, Green, Blue }

fn divmod(a: i64, b: i64) -> (i64, i64) { (a / b, a % b) }

every 10 ms { }                              // several `every` handlers
every 15 ms { }

fn main() {
    let (q, r) = divmod(17, 5);              // tuples: (A, B), t.0, `let (a, b)`
    let o: Option<Point> = Some(Point { x: 0, y: 2 });
    match o {                                // nested patterns
        Some(Point { x: 0, y }) => print("on the axis at ", y, "\n"),
        Some(_) | None => {}
    }
    let c = 2 as Color;                      // checked: panics if no variant
    let d = Color.from_int(7);               // None
    let b = q as bool;                       // q != 0
    for i in (0..10).rev().step_by(3) { }    // 9 6 3 0
    let found = 'search: {                   // a labelled block's value
        for i in 0..10 { if i * i > 20 { break 'search i; } }
        -1
    };
    print("apple" < "banana", " ", (q, r), "\n");   // orderings on strings; (3, 2)
}
```

- **Tuples** `(A, B)`, `(a, b)`, `(x,)`, `t.0`: anonymous structs in the
  struct table (types.rs `Structs::tuple`), so their layout, moves, `==`,
  `clone` and debug information are a struct's. A tuple holding an owner is
  an owner; one holding a view is a view (second-class, as an `Option` of
  one: the one-input rule, never stored); one can't hold both. Printed
  `(1, "a")`; not across C; lldb shows `(1, 2)` (elements `_0`, `_1`).
- **Nested patterns** at any depth in `match`, `if let`, `while let`,
  let-else, `let PATTERN = e;` (irrefutable) and `for PATTERN in`: struct
  patterns `P { x, y: p, .. }`, tuple patterns, string literals, literals
  and `_` inside, `|` alternatives inside. Exhaustiveness and unreachable
  arms by usefulness (Maranget; check/coverage.rs); integers and strings
  are infinite domains (only `_` or a name covers them). Owner values bound
  deep inside move (out of what the function owns) or are bound as views
  (through a view, an index or a global), as explicit accesses would.
- **`n as E`** for a C-like enum E panics, in every build, when no variant
  has the value; **`E.from_int(n)`** gives an `Option<E>`; **`n as bool`**
  is `n != 0`.
- **Ranges** in `for`: `(a..b).rev()`, `.step_by(k)` and chains (k <= 0
  panics); no value passes the range's ends, even at a type's limits.
  (Milestone Q2 made ranges values too.)
- **Labelled blocks** `'l: { ... break 'l v; ... }`; deferred statements
  run as for loops; an unlabelled `break` never leaves a block.
- **`<`, `<=`, `>`, `>=`** on str/String (bytewise, then length) and on
  slices and arrays of integers (`@kl.ord.N`).
- **Several `every` handlers**, under Linux and on bare metal: one timer at
  the gcd of the periods, a dispatcher running each in turn (in
  declaration order) when its period is up; none interrupts another.
- VS Code 0.5.3 runs the newer of the checkout's release and debug klc,
  and restarts the language server when either is rebuilt; chapter 22
  says how to let the debugger read device registers (`process plugin
  packet monitor mmio on`).
- The IR of every earlier program is unchanged (tests/ir.sums).
- Tests: tests/run/tuples, tuple_owners, nested_patterns, nested_owners,
  as_enum, as_enum_panic, ranges_step, step_by_zero, labeled_blocks,
  string_order, every_several; tests/fail/tuple_*, pattern_errors,
  exhaustiveness, quick_errors, from_int_clash, nested_guard; tests/debug
  (`lldb_tuple`); tests/lsp (`quick`); klc fmt's `quick_syntax`.

### Hardware (H)

Milestone H (the plan's §21; the guide's chapters 16, 17, 19 and 21):

```
use board;
use cpu;

#[repr(C, packed)]                           // no padding: a wire format
struct Header { kind: u8, len: u32 }         // 5 bytes; h.len is misaligned

#[repr(align(32))]                           // a cache line of its own
struct Desc { addr: u32, len: u16, flags: u16 }

#[unsafe(link_section = ".kl_dma")]          // an unsafe attribute, as Rust 2024's
#[align(512)]                                // an SD sector's buffer
var SECTOR: [512]u8 = [0; 512];

shared var events: u32 = 0;

interrupt Timer.tick { events.fetch_add(1); } // atomic: nothing lost

fn main() {
    var h = Header { kind: 1, len: 70000 };
    h.len += 1;                              // byte-wise where misaligned
    let n: [size_of(Header)]u8 = [0; size_of(Header)];   // compile-time sizes
    events.fetch_add(1);
    let was = events.compare_exchange(1, 5); // Ok(1) or Err(actual)
    let at = &SECTOR as u64;                 // an address
    cpu.dcache_clean_range(at, 512);         // before a device reads it
    let t0 = cpu.cycle();                    // MFSR CYCLE
    unsafe { cpu.mtsr(cpu.Sr.SCRATCH0, 7); } // bare metal only
}
```

- **Layout**: `size_of(T)`, `align_of(T)`, `offset_of(T, field)`:
  compile-time integers taking the context's type, as literals do (in
  constants and array lengths; not in a struct's own field types).
  Attributes in Rust's syntax (a `#` token, ast.kl's Attr, klk/attrs.kl):
  `#[repr(C)]` (every struct has it), `#[repr(packed)]`,
  `#[repr(align(N))]` on structs, `#[align(N)]` and `#[unsafe(link_section
  = ".x")]` on top-level variables (not in the toolchain's sections:
  `.init_array`, `.text`, `.tdata`...; in `.bss` only when zero). A packed struct is an LLVM packed struct;
  one LLVM can't express (aligned, or holding an aligned type) is written
  with its padding explicit (types.rs `LlLayouts`; every struct and payload
  GEP takes the mapped index; allocas and globals get the alignment). A
  misaligned field of a packed struct is loaded and stored `align 1` (and
  read through an aligned copy where it is an aggregate); a pointer or
  slice to one is refused, as Rust's E0793 (KlaussCPU traps on misaligned
  16- and 32-bit stores). Packed structs hold plain data; the heap refuses
  types aligned beyond 8 (until milestone Q2, which also added
  `packed(N)`); packed and aligned structs cross to C through
  pointers (their layouts checked against clang's on every target). `p as
  u64` and `a as *raw T`. DWARF gives packed fields their offsets.
- **Atomics**: `x.load()`, `store`, `swap`, `compare_exchange(c, n) ->
  Result<T, T>`, `fetch_add`/`sub`/`and`/`or`/`xor`/`max`/`min` on a
  `shared` integer (or element of a shared array) or through a `*T` /
  `*raw T` (in `unsafe`) to an integer. SeqCst only (milestone Q2 added
  Rust's orderings and bools). LLVM's atomics:
  x86's instructions; on KlaussCPU plain loads and stores, and `__sync_*`
  calls for the rest (musl's LR/SC loops under Linux, klausscpu-runtime's
  atomic.c with interrupts off on bare metal, which klc links when used).
- **Intrinsics** (`use cpu;`, lib/cpu.kl, `#[intrinsic]`): `mfsr(Sr.X)`,
  `mtsr` (unsafe), `cycle`, `wait`, `delay`, `fence`, the cache's whole
  and range operations, `dcbz` (unsafe); milestone Q2 added the TLB's
  instructions and `syscall`. Inline asm in the IR on KlaussCPU,
  a runtime function for the cache controller, the mock's functions on the
  PC. Supervisor-only ones are compile errors for klausscpu-linux; the
  register must be a constant.
- **The mock** has device behaviour: mock time (100 cycles an access), the
  timer counting and setting its pending bit, the UART's TX to stdout with
  TX_BUSY and its RX FIFO (`uart=HEX`), the cache controller's status and
  geometry, a system-register file; a register `KL_MMIO_MOCK` names stays
  plain.
- The IR of every earlier program is unchanged (tests/ir.sums).
- Tests: tests/run/layout, ffi_repr, atomic_every, cpu_user; tests/hw/
  atomic_irq, cpu_mock, cpu_baremetal; tests/fail/layout_errors,
  packed_views, atomic_errors, cpu_linux, cpu_errors; examples/atomic_ticks;
  klc fmt's `hardware_syntax`; tests/lsp (`hardware`); tests/doc.

### Floating point (N)

Milestone N (the plan's §22; the guide's chapter 2): `f64` only (Graham,
2026-11-24), IEEE 754 double precision, software floating point on
KlaussCPU.

```
use fmt;
use text;

fn main() {
    let volts = 2048.0 * 3.3 / 4095.0;           // literals: 1.5, 2.0, 1e-3
    let t = 1.0 / (1.0 / 298.15 + (volts / 1.65).ln() / 3950.0) - 273.15;
    print(volts, " ", [0.5, 1e-7], "\n");     // 1.6504029304029304 [0.5, 1e-7]
    fmt.print_fixed(t, 2, 0);                  // Rust's {:.2}
    let x = text.parse_float("2.5e-3").unwrap(); // Rust's parse::<f64>()
    let n = (x * 1e6) as i64;                    // toward zero, saturating
    let angle = 1.0.atan2(2.0).to_degrees() + f64.PI.sin() + u8.MAX as f64;
}
```

- **The type**: literals with a `.` and a digit or an exponent (an integer
  literal is never an f64), `+ - * / %` (fmod), unary `-`, compound
  assignment, IEEE comparisons (`==` on structs and arrays field by
  field), `as` between integers and f64 (Rust's: to nearest; toward zero,
  saturating, NaN to 0, through `llvm.fpto[su]i.sat`), constants folded
  with Rust's arithmetic, `shared` f64 globals. Refused with a message:
  float patterns, `match` on f64, `as bool`, bitwise operators, atomics,
  `f32`.
- **Methods**: Rust's (`abs sqrt floor ceil round trunc fract min max clamp
  powi powf exp ln log10 log2 sin cos tan asin acos atan atan2 hypot signum
  copysign to_degrees to_radians is_nan is_finite is_infinite
  is_sign_negative is_sign_positive to_bits`) and `f64.from_bits`, as
  `hir::ExprKind::FloatOp` (klk/check.kl, klk/lower.kl);
  `f64.PI`, `f64.INFINITY`, `f64.NAN`, `f64.MAX`, ...; `u8.MAX`, `i64.MIN`.
  The exactly rounded ones give the same bits everywhere (LLVM's
  intrinsics; `min`, `max`, `clamp`, `signum` and `powi` written out); the
  rest call libm (glibc, musl, picolibc), which may differ in the last bit
  (also between -O0 and -O2: LLVM folds a call on constants with the
  host's libm).
- **Text**: `print` as Rust's `{}` at the top and `{:?}` inside values
  (`1`, `0.1`, `NaN`, `[1.0, 1e-7]`), `fmt.fixed` as `{:.N}`,
  `text.parse_float` as `parse::<f64>()`: runtime/klrt.c's integer-only
  decimal conversion (Go's strconv method), the same text on every target,
  checked against Rust's on 1.4 million values; `display.float` for the
  7-segment display.
- **C**: f64 is `double`, alone and in structs (x86-64's SSE eightbytes in
  klk/cabi.kl). DWARF: a typedef `f64` of `double`; kl_lldb.py shows it as
  Kl prints it.
- **The toolchain**: on KlaussCPU each operation is a call of compiler-rt's
  soft-float routines (`__adddf3`, ...): bare metal links the builtins
  archive (the kit's, else the toolchain's), Linux gets it from clang; libm
  is musl's or picolibc's (hosted builds add `-lm`). About 60 instructions
  an add, 115 a divide, 870 a `sqrt`, 1600 a `sin` on the emulator
  (tools/float_cost.kl). The routines keep no state, so handlers may use
  f64.
- The IR of every earlier program is unchanged (tests/ir.sums): libraries'
  f64 functions and f64 generic types are emitted only when used.
- Tests: tests/run/float_basics, float_exact (bit-exact against Rust),
  float_methods, float_text and float_text_many (printing and parsing
  against Rust), float_every, ffi_float; tests/fail/float_errors,
  float_syntax; examples/sensor_maths; tests/debug/float; klc fmt's
  `float_literals`; tests/lsp (`floats`).

### Quick wins 2 (Q2)

Milestone Q2 (the plan's §24; the guide's chapters 2, 3, 7, 13, 16, 17,
19 and 21), built in parts. Patterns:

```
enum Msg { Say(String), Move(i64, i64), Quit }

fn kind(c: u8) -> str {
    match c {
        'a'..='z' | 'A'..='Z' => "letter",      // range patterns, as Rust's
        d @ '0'..='9' if d > '0' => "digit",    // `x @ p` bindings
        '0' => "zero",
        ..=31 | 127 => "control",
        128.. => "high",
        32..=126 => "other",                    // every u8 covered: no `_`
    }
}

fn main() {
    let t = (1, "a", true, 4);
    let (first, .., last) = t;                  // `..` in tuple patterns
    let m = Msg.Move(3, 4);
    match m {
        Msg.Move(x @ 0.., ..) => print(x),      // and in variant patterns
        whole @ Msg.Say(_) => print(whole),     // the owner moves into whole
        _ => {}
    }
}
```

- **Range patterns** `a..=b`, `a..b`, `a..`, `..=b`, `..b` on every
  integer type and on characters (u8); the bounds are literals or
  `T.MIN`/`T.MAX`; an empty range is an error; no ranges of f64 or
  strings. **Exhaustiveness** follows rustc: integers are finite domains
  split at the ranges' ends (check/coverage.rs), so literals and ranges
  covering a type need no `_`, a `_` after them is never reached, and
  what is missing is shown as ranges (`` `i64.MIN..=-1` ``, `` `6..=u8.MAX`
  ``); ranges sharing an end get rustc's warning. A match with a range takes
  the nested lowering (two compares a range); others keep their IR.
- **`x @ p`**, Rust's rules: a copy of a plain value; an owner out of an
  owned place moves into x, and p may bind only parts that own nothing;
  through a view, x is a view of the whole and p's names views of the parts
  (read-only when p binds any). At any depth, in every pattern form;
  hover, rename and lldb see x as any local.
- **`..` in tuple and variant patterns**: `(a, ..)`, `(.., z)`, `(a, ..,
  z)`, `(..)`, `Some(..)`, `V(x, .., z)`, once per pattern.
- Tests: tests/run/range_patterns, at_patterns, rest_patterns,
  range_overlap; tests/fail/range_pattern_errors, range_exhaustiveness,
  at_pattern_errors, rest_pattern_errors; tests/lsp (`patterns_q2`);
  tests/debug (`lldb_patterns`); klc fmt's `pattern_syntax_q2`.

Range values:

```
struct Window { rows: Range<u8>, cols: RangeInclusive<i16> }

fn upto(n: u8) -> RangeInclusive<u8> {
    0..=n                                       // a RangeInclusive<u8>
}

fn main() {
    var r = 2..6;                               // a Range<i64>
    r.end = 8;                                  // a Range's fields
    let w = Window { rows: 1..4, cols: -2..=2 };
    print(r, " ", r.len(), " ", r.contains(7), " ", w, "\n");   // 2..8 6 true Window { ... }
    for i in upto(9).rev().step_by(3) { }       // 9 6 3 0, as on `(0..=9)`
    for i in r { }                              // r is copied, still usable
    let q = upto(5);
    print(q.start(), q.end(), q.is_empty());    // a RangeInclusive's methods
}
```

- **`a..b` and `a..=b` are values** of the built-in generic types
  `Range<T>` and `RangeInclusive<T>` (T an integer type, the ends' type
  chosen as a `for` loop's: `0..n` takes n's, `0..10` is i64). Each
  instantiation is a struct in the struct table (types.rs
  `Structs::range`, `StructDef::generic`), as `Option<T>` is an enum in
  the enum table, so layout, copies, `==`, printing (`0..10`, as Rust's
  `Debug`), DWARF and the language server treat it as a struct. Plain data:
  `for i in r` leaves r usable. Rust's names: a `Range`'s fields `start`
  and `end`, a `RangeInclusive`'s methods `start()` and `end()`;
  `contains(x)`, `is_empty()`, `len()` (a u64 for every T; 2^64 values
  panic). `for` over a range value, with `.rev()` and `.step_by(k)` chains,
  is the loop over the same literal range (check/range_values.rs).
- **No iterator values** (until I-b, which made ranges iterators:
  `Iterator`'s methods work on them, milestone I below): `.rev()` and
  `.step_by(k)` stayed `for`'s (`let s = r.rev();` was an error naming the
  form that works until milestone E made `rev()` a value, below), and
  no other adapters (closures or iterator values;
  `sum`, `count`, `min`, `max`, `nth` left out: each is `len()`, an end,
  or a loop). No `a..`, `..b` or `..` values. Not across C.
- Programs without range values keep their IR. Tests: tests/run/
  range_values, range_len_panic; tests/fail/range_value_errors,
  range_value_syntax, range_value_open, range_value_chain,
  range_value_shadow; tests/lsp (`range_values`); tests/debug
  (`lldb_range`, kl_lldb.py's summary `0..10`); tests/doc (a range in a
  signature); klc fmt's `range_values_q2`.

Hardware (what milestone H left; the guide's chapters 16, 17, 19 and 21):

```
use cpu;
use atomic.{Ordering};

#[repr(packed(4))]                          // C's #pragma pack(4)
struct Record { kind: u8, count: u32, stamp: u64 }   // 16 bytes, 4-aligned

#[repr(align(64))]
struct Line { x: u64 }

shared var ready: bool = false;             // atomics on bool
shared var hits: u32 = 0;

fn main() {
    let lines = alloc([]Line, 8);           // the heap gives 64-alignment
    defer free(lines);
    hits.fetch_add(1, Ordering.Relaxed);    // Rust's orderings
    ready.store(true, Ordering.Release);
    let r = unsafe { cpu.syscall(172, 0, 0, 0, 0, 0, 0) };   // getpid (Linux)
    unsafe { cpu.tlbinv(); }                // the TLB's (bare metal)
}
```

- **The TLB instructions and SYSCALL** (lib/cpu.kl): `cpu.tlbwi()`,
  `tlbr()`, `tlbp()`, `tlbinv()`, `unsafe`, bare metal only (the mock
  models a 32-entry TLB); `cpu.syscall(n, a0, ..., a5) -> i64`, `unsafe`, a
  real system call under the board's Linux (klausscpu's ABI, the raw
  result: a negative errno on failure, Kl's stdout flushed first), on the
  PC the mock's `read`/`write`/`getpid`/`gettid` as the PC's own and ENOSYS
  for the rest, refused on bare metal (no kernel).
- **`#[repr(packed(N))]`**: each field and the struct at most N-aligned,
  as Rust's and C's `#pragma pack(N)` (checked against clang); only a
  field aligned beyond N may be misaligned (accessed byte-wise, no views
  of it). DWARF and hover show it.
- **The heap for over-aligned types**: `alloc`, `[dyn]` growth and `clone`
  of a type aligned beyond 8 use the C library's `posix_memalign` on every
  target (klrt.c `kl_alloc_aligned`, `kl_dyn_reserve_aligned`), leak-
  and checked-build-tracked as any block.
- **Orderings and atomic bools**: lib/atomic.kl's `Ordering { Relaxed,
  Release, Acquire, AcqRel, SeqCst }` as an atomic operation's optional
  last value (a constant; `compare_exchange` takes two), Rust's invalid
  combinations refused in its lint's words, `atomic.fence` and
  `atomic.compiler_fence`; without one, SeqCst with the IR as before.
  `shared var` bools and `*bool` have Rust's `AtomicBool` operations
  (`fetch_nand` too, kept 0/1), integers gain `fetch_nand`. On KlaussCPU
  the orderings only restrain the compiler (one in-order core; a
  read-modify-write is the same `__sync_*` call whatever the ordering).
- Earlier programs keep their IR (tests/ir.sums). Tests: tests/run/
  cpu_syscall, packed_n, ffi_packed_n (with pack.c), heap_aligned,
  atomic_orderings, atomic_bool; tests/hw/cpu_tlb, atomic_bool_irq;
  tests/fail/cpu_tlb_linux, cpu_syscall_baremetal, packed_n_errors,
  atomic_order_errors; tests/lsp (`hardware_q2`, `atomics_q2`);
  tests/debug (`lldb_packed`); tests/doc (the `atomic` and `cpu` pages).

`every` and floating point (what Q and N left; the guide's chapters 2,
13, 19 and 21):

```
use fmt;

shared var fast: u32 = 0;
shared var slow: u32 = 0;

every 7 ms { fast += 1; }                   // under Linux, a signal only
every 11 ms { slow += 1; }                  // when one of them is due

fn main() {
    wait until slow == 3;
    fmt.print_sci(1234.5, 0);               // 1.2345e3   Rust's {:e}
    fmt.print_sci_fixed(1234.5, 2, 9);      //    1.23e3  Rust's {:9.2e}
    print(f64.FRAC_PI_2, " ", f64.MANTISSA_DIGITS, "\n");   // all of std::f64::consts; a u32
}
```

- **Several `every` under Linux: a one-shot timer.** The runtime keeps each
  handler's next deadline on CLOCK_MONOTONIC and arms a POSIX timer
  (`timer_create`, `timer_settime` with `TIMER_ABSTIME`, still SIGALRM)
  for the earliest, so the program is woken only when a handler is due
  (`every 7 ms` and `every 11 ms`: 663 signals in 3 s, not 3003). Each due
  handler runs once a wake-up, by deadline, those due together in
  declaration order; deadlines advance by their period (no drift), and a
  run missed by a whole period is lost, as with one `every` and on bare
  metal. klc's gcd warning is gone. One `every` keeps its periodic
  `setitimer`, and bare metal its gcd tick (its timer has only a period
  register whose write restarts the count): their IR is unchanged.
- **Scientific notation** (lib/fmt.kl): `fmt.sci(&s, x, width)` and
  `fmt.print_sci(x, width)` are Rust's `{:e}` (the shortest digits:
  `1e3`, `1.5e-7`, `0e0`), `fmt.sci_fixed(&s, x, places, width)` and
  `fmt.print_sci_fixed(x, places, width)` its `{:.Ne}` (rounded from the
  exact value, a tie to even: `{:.0e}` of 2.5 is `2e0`); klrt.c's
  integer-only `kl_f64_sci` on every target, checked against rustc on 4000
  random values.
- **All of Rust's f64 constants**: `std::f64::consts` (`f64.FRAC_PI_4`,
  `f64.LOG2_E`, ...) and f64's associated ones, bit for bit Rust's, the
  integer ones (`f64.MANTISSA_DIGITS`, `f64.DIGITS`, `f64.RADIX`: u32;
  `f64.MAX_EXP`, `f64.MIN_EXP`, `f64.MAX_10_EXP`, `f64.MIN_10_EXP`: i32)
  with Rust's types; hover and completion show each one's type and value.
- Only programs with several `every` change their IR (under Linux:
  tests/run/every_several and every_fast_tick). Tests: tests/run/
  every_fast_tick (no warning), float_sci, float_sci_places, float_consts;
  tests/fail/float_const_errors; tests/debug (`lldb_every`); tests/lsp
  (`floats`); lib/fmt.kl's doc tests.

C interop extras (what milestone F left; the guide's chapters 16 and 21):

```
// main.kl                                     // helpers.c
use c;                                         #include <stdarg.h>
                                               int counter;
extern fn printf(fmt: *const u8, ...) -> i32;  const char *name = "C";
extern fn vsum(n: i32, ...) -> f64;            double vsum(int n, ...) { ... va_arg(ap, double) ... }
extern var counter: i32;                       // a C global, read and written
extern let name: *raw u8;                      // one Kl only reads

fn main() {                                    // klc run main.kl helpers.c
    unsafe {
        printf(c.ptr("%d %ld %.2f %s\n\0"), 7, 5 as i64, 2.5, name);
        counter += 1;
        print(vsum(2, 1.5, 2.0), " ", counter, "\n");
    }
}
```

- **Variadic C functions**: `extern fn printf(fmt: *const u8, ...) -> i32;`
  (`...` last, after a named parameter, only on an `extern fn`). The values
  after the named ones get C's default argument promotions (check/varargs.rs):
  `bool`, `i8`, `i16` to `int` sign-extended, `u8`, `u16` to `int`
  zero-extended, `i32`/`u32`/`i64`/`u64`/`f64`/pointers as they are, an
  untyped integer literal an `i32` (an error if it doesn't fit: `n as i64`
  for `%ld`), `null` a `*raw u8`; structs, tuples, arrays, slices, strs,
  Strings, `Option`s, enums, function values and `()` are errors saying
  what to pass. Lowered as clang does (`call i32 (ptr, ...) @printf`,
  KlaussCPU's `i32 signext`). A well-known variadic function declared
  without `...` stays an error, with a quick fix adding it; Kl defines no
  variadic function. `print` and `printf` share C's `stdout`.
- **C globals**: `[pub] extern var NAME: T;` and `extern let NAME: T;` (Kl
  only reads it), the C symbol NAME, a plain-data type (integers, `bool`,
  `f64`, C-like enums, raw pointers, structs and arrays of those); every
  read, write and `&` is `unsafe`, as a Rust extern static's; never a
  constant; not `errno` (thread-local). `@NAME = external global T`, no
  DWARF of its own (lldb shows it from C's). Hover, rename refused (the
  name is C's), `klc doc`, the grammars (extension 0.5.6).
- **A Kl library for C**: `klc build --lib FILE.kl [FILE.c...] [-o
  libNAME.a]` writes a static archive (the program's object, Kl's runtime
  and the C files' objects; `llvm-ar`, `KLC_AR` overrides) and the C header
  `NAME.h` beside it (klk/cheader.kl: the `export fn`s' prototypes and the
  structs they use, `char *` for a pointer to `u8`, packed and aligned
  structs with their attributes). No `fn main` (an error), no `every` or
  `interrupt`; a constructor (`@llvm.global_ctors`) runs `kl_rt_init`
  before C's `main`, so the leak report and checked builds work, `print`
  shares C's `stdout`, a panic exits with 101, and `os.args()` is empty.
  the hosted targets; bare metal is refused (crt0 runs no
  constructors and halts); one Kl library per C program.
- Earlier programs keep their IR. Tests: tests/run/ffi_varargs (printf,
  snprintf and va.c's own `va_arg` readers, past the registers, on all
  three targets), ffi_globals (all three), c_library and c_library_panic
  (a C program linking the library: tests/suite.rs's `// c-main:`;
  tests/board.sh links them with the board's clang, board-native.sh builds
  one with the board's klc); tests/fail/ffi_varargs_errors,
  ffi_varargs_syntax, ffi_variadic, ffi_dup_names, ffi_globals_errors,
  lib_main, lib_every, lib_baremetal; tests/lsp (`c_interop_q2`),
  tests/debug (`lldb_ffi`: a C global), tests/doc, klc fmt's
  `c_interop_q2`, the guide's chapter 16 (its `c-main=` blocks).

C unions and bitfields (the last of milestone F's leftovers; the guide's
chapters 16 and 21):

```
// main.kl                                     // flags.c
union Num { i: i64, f: f64 }                   union num { int64_t i; double f; };
struct Flags {                                 struct flags {
    ready: bool bits 1,                            bool ready : 1;
    mode: u8 bits 3,                               uint8_t mode : 3;
    level: i8 bits 4,                              int8_t level : 4;
    _: u32 bits 0,                                 uint32_t : 0;
    tail: u16,                                     uint16_t tail;
}                                              };
extern fn half(x: Num) -> Num;                 union num half(union num x);

fn main() {
    var n = Num { f: 3.0 };                    // a literal names one field
    n.i = 1;                                   // writing a field: safe
    let f = Flags { ready: true, mode: 5, level: -3, tail: 7 };
    print(unsafe { half(n).f }, " ", f.level, "\n");   // reading one: unsafe
}
```

- **Unions**: `union U { ... }` (Rust's word, contextual: `union` stays a
  name elsewhere), a struct in the struct table (`StructDef::union`) whose
  fields all start at offset 0; size the largest field's rounded up to the
  alignment, the largest field's (types.rs `c_layout`). Plain data only (no
  owners, views, strings, `Option`s, tuples or function values; src/
  cdata.rs). A literal names exactly one field, the rest zeroed; writing a
  field is safe, reading one (or `&u.f`, `u.f += 1`) is `unsafe`; no `==`
  and no struct patterns; printed `U { .. }`; the borrow checker takes all
  its fields as one place (borrow.rs `Proj::Union`). LLVM type `%union.U =
  type <{ [N x i8] }>`, every field at element 0; DWARF a union type.
- **Bitfields**: `name: T bits N` in a struct or union (T an integer type
  or bool; `_: T bits N` unnamed, `_: T bits 0` zero-width), laid out by the
  System V rules clang uses on x86_64 and KlaussCPU alike (checked by a
  fuzzer against clang's record layouts on both targets and its values on
  the PC). Read by loading the 1 to 8 bytes holding the bits, shifting and
  masking or sign-extending; written by merging into those bytes only
  (lower/cdata.rs); a value too wide is cut as C cuts it, a literal that
  doesn't fit is an error. No `&`, `offset_of` or pattern of one; not in a
  packed struct. DWARF bitfield members (lldb shows `(u8:3) f.mode = 5`).
- **Across C**: both by value (cabi.rs classifies a union's eightbytes by
  all its fields: SSE only when every scalar is an f64; a bitfield is
  INTEGER) and through pointers, tested against clang on all three targets;
  the `--lib` header writes `union U { ... };` and `uint8_t mode : 3;`.
- Earlier programs keep their IR. Tests: tests/run/ffi_unions (cdata.c:
  layouts, values both ways, by value past the registers, C calling Kl's
  exports; all three targets), unions_bitfields, c_library (a union and a
  bitfield struct in the header); tests/fail/union_decl_errors,
  union_errors; tests/lsp (`unions_q2`), tests/debug (`lldb_unions`),
  tests/doc (a union page), klc fmt's `unions_bitfields_q2`; the grammars
  (extension 0.5.7).

The review's fixes (plan §24, "The review's fixes"; Q2-21 to Q2-28):
`use cpu;` and `use atomic;` together compile (intrinsics aren't C
symbols; the suite now compiles README's programs); the `--lib` header
puts `const` on the right level (`char *const *argv`), writes `pack(16)`
for `packed(N)` above 16, works from C++ (`KL_NORETURN`, C++ keywords
renamed) and is never written over a file klc didn't write; `wait until`
reads C globals afresh (volatile) on every test; the mock's TLB registers
keep the CPU's bits; a `RangeInclusive`'s `start()`/`end()` are values, not
places; `x @ p`'s view of the whole value is read-only in the arm's guard
(as Rust), and writable when p's names are only copies; clearer errors
for range-pattern bounds (`n..=9`, `0..=(9)`, `a...b`), ranges as structs,
literal expressions through `...` (`1 << 40` is an `int`, or an error),
unions and bitfields; doc examples may say `targets=x86,baremetal`.
**A compatibility note**, reversed in milestone X: Q2 gave a program with
a module file `atomic.kl` (`use atomic;`) klc's error for a file named
like a built-in library ("`use atomic;` is ambiguous"). Since X the
program's own `atomic.kl` wins, as a `cmp.kl` does, and klc's library is
hidden from that program.

### Generics (U)

Milestone U (the plan's §23; the guide's chapter 10): generic
functions, structs, enums and `impl` blocks, with Rust's bounds. A generic
body is checked once, against its type parameters' bounds, so no caller
can break it; each list of type arguments the program uses compiles an
instance (monomorphization), as if written by hand.

```
fn max<T: PartialOrd + Copy>(a: T, b: T) -> T {
    if b > a { b } else { a }
}

struct Stack<T> {
    items: [dyn]T,
}

impl<T> Stack<T> {
    fn new() -> Self { Stack { items: [] } }
    fn push(var self, x: T) { append(&self.items, x); }
}

impl<T: PartialOrd + Copy> Stack<T> {
    fn largest(self) -> Option<T> {           // only for a T that orders and copies
        if self.items.len == 0 { return None; }
        var best = self.items[0];
        for x in self.items { best = max(best, x); }
        Some(best)
    }
}

enum Tree<T> { Leaf, Node(box Tree<T>, T, box Tree<T>) }

fn main() {
    print(max(3, 4), " ", max.<u8>(200, 100), "\n");   // max<i64>, max<u8>
    var s = Stack.<i64>.new();                         // or: var s: Stack<i64> = Stack.new();
    s.push(5);
    print(s.largest(), "\n");                          // Some(5)
    let t: Tree<i64> = Tree.Leaf;
    free(s.items);
}
```

- **Bounds**: `Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`,
  `Debug`, `Display`, each required for its operation on a `T` (`==` needs
  `PartialEq`, `print` `Display`, using a `T` twice `Copy`); which types
  have each is the operation's own check (klk/traits.kl, shared by the
  operation and the bound), and `klc doc`'s built-ins page describes them.
  A missing bound is an error at the operation, with a quick fix adding
  it; a call whose types lack one, an error at the call with the reason
  ("`f64` isn't `Ord`: an f64 may be NaN").
- **Inference** from the arguments, then the expected type, then the
  arguments needing a type (literals, `None`, `Stack.new()`); or written,
  `f.<i64>(...)` (Rust's `::<`).
- **Ownership**: a `T` without `Copy` moves like an owner; a type argument
  is a storable type (no view, `()` or `!`); a body that drops a `T`
  unmoved got a warning (it leaked for an owner, and a generic body can't
  free it), which A replaced by the drop itself. `match` through a view binds a `T` by address; the binding
  modes are written in the typed tree, so lowering never guesses them.
- **Limits**: no `where`, defaults, const generics or generic constants;
  no generic `extern`/`export fn`, `main`, `test fn`, union, bitfields or
  `#[repr]`; polymorphic recursion that grows its types is refused where
  written (the expansive-cycle test); the bounds' names are reserved for
  milestone W's traits (now built: see Traits (W)).
- **Code**: instances are named `max<i64>`, `Stack<i64>.push` (symbols
  `"kl::max<i64>"`, `"kl.coll::Stack<geo.Point>.push"`), in messages, the
  debugger (`b max<i64>`) and backtraces; only what is reached is compiled.
  A generic program's code costs what the same code written by hand does
  (the plan's §23.17 has the measurement).
- **Tools**: hover shows parameters, bounds and a call's `T = i64`;
  completion of bounds and of an instance's methods; rename of a type
  parameter; signature help; `klc doc` shows templates, never instances;
  Vim and VS Code (0.6.0) colour the bounds.
- **Compatibility**: `==` on a value holding a raw slice by value (a
  struct's field, an `Option`'s payload) now needs `unsafe` at any depth,
  as on a raw slice itself (it reads what the slice points to); and the
  eight bound names can't name an item, a module or a type parameter. No
  program of the tests and examples was affected.

### Traits (W)

Milestone W (the plan's §25; the guide's chapter 11): user `trait`s and
`impl Trait for Type` (for user types and built-in ones), bounds naming
them, Rust's `derive` for orderings, deep `drop`. U's eight bounds became
ordinary traits of a prelude (lib/prelude.kl) whose built-in
implementations are U's own checks; no program written for U changes in
behaviour, accepted or refused, or in its IR (tests/ir.sums).

```
trait Shape {
    fn area(self) -> i64;
    fn describe(self) -> String { format("area ", self.area()) }   // provided
}

struct Square { side: i64 }
impl Shape for Square {
    fn area(self) -> i64 { self.side * self.side }
}

fn total<T: Shape>(xs: []const T) -> i64 {       // total<Square>: a plain call
    var sum = 0;
    for i in 0..xs.len { sum += xs[i].area(); }
    sum
}

#[derive(PartialOrd, Ord)]
struct Version { major: u32, minor: u32 }

impl Display for Version {
    fn fmt(self, f: *Formatter) { f.write(self.major, ".", self.minor); }
}

struct Conn { fd: i64, open: bool }
impl Drop for Conn {
    fn drop(var self) { print("closing ", self.fd, "\n"); }
}

fn main() {
    let v = Version { major: 1, minor: 2 };
    print(v, " ", v < Version { major: 1, minor: 10 }, " ", Some(v), "\n");
    let c = Conn { fd: 3, open: true };
    drop(c);                       // runs Conn's Drop, then frees what c owns
}
```

- **Traits**: required and provided methods, associated functions, the
  three receivers, `Self`, supertraits (`trait B: A`); `impl`s for structs,
  enums and built-in heads (`i64`, `String`, `[dyn]T`, `Option<T>`, tuples,
  `box T`, ...), written for all of a type (`impl<T: Shape> Shape for
  Stack<T>`; a box as `impl<T: Shape> Shape for box T`). Calls: `x.m()`,
  `Trait.m(&x)`, `T.f()`, `Self.f()`, `Type.m`, function values. `x.m()`
  looks at the type's own methods, then a function-typed field, then the
  traits the file sees, so no call written before W changes meaning.
- **Static dispatch only**: every trait call is one function, found when
  the instance is made (`Shape<Square>.area`); no `dyn Trait`, no vtables.
  An enum with a variant per type and a `match` stands in for trait
  objects.
- **Coherence**: an `impl` is in the module of its trait or of its type
  (built-in types: the trait's); the prelude's traits for built-in types
  are klc's alone. At most one `impl` per trait and head; no blanket,
  per-instance or view `impl`s.
- **The prelude**: `Clone`, `Copy`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`,
  `Debug`, `Display`, `Drop`, with `Formatter` (`f.write`,
  `f.write_debug`) and `drop`; lib/cmp.kl (`use cmp;`) has `Ordering`,
  `max` and `min`. A program's own `cmp.kl` wins; its own `Drop`,
  `Formatter`, `drop` or `cmp` hides the prelude's name.
- **Printing and equality**: `print`, `format`, `append` show a value at
  the top with `Display` and inside another with `Debug`; a user `impl
  PartialEq` replaces the automatic `==` everywhere (including the `==`
  of types holding it); `bool` is ordered; structs and enums are ordered
  by `#[derive(PartialOrd, Ord)]` or an `impl`, and not otherwise (a
  derived `cmp` calls each field's `cmp`, `partial_cmp` and `<` the
  fields' `partial_cmp`). At the top, a view or box of a value with its own
  `Display` prints with it. A `Formatter` is used only through a
  `*Formatter`: `f.write`, a local copy, passing it on; nothing else.
  `clone(x)`, `x.clone()` and `Clone.clone(&x)` agree, and a `Copy`
  instance is copied whatever the generic `impl Clone` says.
- **Deep drop**: `drop(x)` frees everything `x` owns, depth first, each
  `Drop` first; a `Drop` never runs on an all-zero value (what `take` and
  `alloc` leave); a type with a `Drop` is move-only, and `Clone` only by
  its own `impl Clone`; an `impl Drop` takes no bounds and is for every
  instance. `free` stays shallow. (W dropped nothing at the end of a scope;
  A does: "Automatic drop (A)" below.) The drop warning (U) gained the help
  line "`drop(x)` frees a value and everything it owns", and went with A.
- **Not there** (generic traits, associated types and constants and
  `where` came with I): `dyn`, `impl Trait` types, blanket impls, `unsafe trait`, a trait
  method on a `str` or any view, `drop` as a function value or method.
- **Handlers and globals**: a user `Display`, `PartialEq`, `Clone` or trait
  method runs where the operation does, so the handler (no heap) and
  global-owner (no view of a top-level owner across the call) rules follow
  the program's `impl`s; `drop` in a handler (by hand or automatic, A) is
  heap use only for a type that owns memory.
- **Tools**: the language server (hover, go to definition and
  implementation, completion, rename, references, quick fixes for missing
  methods, `use`, `derive`), `klc doc` (a section per trait, "The prelude"),
  `klc fmt`, lldb names `Shape<Square>.area`, Vim and VS Code 0.7.0.
- **Tests**: tests/run/traits_*.kl and traits_modules, traits_shadow;
  tests/fail/traits_*; tests/debug/traits; tests/lsp/traits; the guide's
  chapter 11 (every fence).

### The open items after W (X)

Milestone X (the plan's §26) finishes what W left: no program written
before it changes in behaviour, diagnostics or IR without `-g`, except
as listed here.

- `S.m`, a trait's method on a generic type named bare, is a function
  value: `let h: fn(*const S<i64>) -> i64 = S.m;` takes `Self` from the
  function type expected, as `Tr.m` does. A trait's function of an enum
  works as a struct's, as a value (`Level.rank`, `Tree.size`,
  `Tree.<i64>.clone`) and called (`Tree.size(&t)`, `Tree.<i64>.eq(&t,
  &u)`), and a generic type named bare reaches the prelude's traits it
  has automatically or by a derive (`D.eq(&a, &b)`, `S.clone(&s)`).
- Type arguments written on a type without parameters before a trait's
  function (`P.<i64>.size(&p)`), which W ignored, are an error, as they
  are before an inherent one: "`P` isn't generic".
- A type holding a `*Formatter` (`Option<*Formatter>`, a tuple, `*raw
  *Formatter`, `[]raw *Formatter`) is refused where it is written: a
  `*Formatter` is never held in another value. (One existing fail test's
  error moved to the type.)
- `klc doc` lists under each struct and enum, "Automatic", the prelude's
  traits it has without an `impl` (equality, `Clone`, `Debug`, `Display`,
  `Copy` where structural), as the checker decides them.
- The drop warning (U's D23; gone with A, which drops the value) had the
  quick fix its help names: `drop(x);` at the body's end, before a `return` or a new value (in braces with a
  `match` arm's body), `drop(...)` around a discarded value, `drop` for
  `free` of a box; only where the result compiles with the warning gone.
- tests/run/traits_names: names across modules (three `Point`s, two traits
  with an `area`), each instance its own symbol (`Shape<geo.Point>.area`).
- `use atomic;` with the program's own `atomic.kl` takes that file (Q2's
  n6 reversed); the older libraries' names stay ambiguous with a file's.
- A breakpoint on a function's name stops after its parameters are stored
  (the stores carry no location, as clang's): `frame variable *self`
  there is right. Only `-g` IR changes.

### Automatic drop (A)

Milestone A (the plan's §27, the guide's chapter 6): owners are
dropped where their scope ends, in every program, with no attribute. The
rest is as before: `free` is shallow, `drop(x)` is the deep early release,
`defer free(x)` and `defer drop(x)` work as they did, and a program whose
owners were all moved on every path has the same IR.

```
struct Entry { key: String, tags: [dyn]String }

fn main() {
    var e = Entry { key: format("a"), tags: [] };
    append(&e.tags, format("b"));
    print(e.key, " ", e.tags.len, "\n");
}                                  // e is dropped here: key, tags, each tag
```

- **What is dropped**: owners (`box T`, `box []T`, `[dyn]T`, String, types
  with a user `Drop`, and structs, tuples, enums and arrays holding one),
  deeply, a `Drop` first (unless its bytes are all zero). Not dropped:
  views, raw pointers, top-level variables (assigning one drops the old
  value), a value given to `forget`, anything alive at a panic, `os.exit`
  or a `-> !` call. `os.File` has no `Drop` yet: `close` it.
- **Where**: a block's end, a loop body's each pass, a `match` arm's end,
  `return`, `break`, `continue`, `?` and a `let ... else`'s else block, in
  reverse order of declaration, interleaved with `defer`s by position;
  parameters after the locals, the last first. A move cancels the drop (no
  code at all when moved on every path); a partial move drops the rest;
  assignment stores the new value, then drops the old one, except through
  a raw pointer (`*r = v` drops nothing, as Rust's `ptr::write`). A value
  moved as an operand is dropped at an exit a later operand takes (`f(x,
  g()?)`).
- **Temporaries** are dropped at the end of their statement, with Rust
  2024's scopes (an `if` or `while` condition, the right operand of `&&`
  and `||`, a block's last expression, a `match` arm body and guard; an
  `if let`'s scrutinee's temporaries live to the statement's end, Rust
  2021's order).
  An owner an `if`, `match` or block lends as its value lives to the end
  of the statement. A view `let` of a temporary (`let w: str =
  format(...)`, also through `if`/`match`/block values) keeps it alive to
  the block's end; through a call it doesn't. `let _ = e` binds nothing.
- **`forget(x)`** (Rust's `mem::forget`) gives an owner up without dropping
  it. Of a view or a raw pointer it is an error, of a value that owns
  nothing a warning.
- **Errors**: a view in use after the drop of what it views (at a block's
  end, an arm's end, a temporary's statement, an assignment), a view of a
  top-level variable's heap memory in use across a drop that runs a user
  `Drop`, a part moved out of a value whose type has a `Drop` (Rust's
  E0509: use `take` or `swap`), and in an `every` or interrupt handler an
  automatic drop that frees memory (one the analysis removed, a moved or
  empty value, doesn't count).
- **Warnings**: a local dropped after a raw pointer was made from it ("`buf`
  is dropped here, freeing the memory a raw pointer was made from", with
  the quick fixes "insert `forget(buf);`" and "insert `drop(buf);`"; it
  follows a pointer by how it is made, not through the loans); a raw
  pointer kept from a temporary; a literal that can make a live all-zero
  value of a type with a `Drop`, whose `Drop` W's rule skips
  (`#[allow(all_zero_drop)]` on the struct or enum silences it). A checked
  build reports a live all-zero value at its automatic drop and names what
  a drop was dropping in its panics (`double free (dropping `b`)`).
- **Generic code**: a `T` not moved is dropped, as each instance needs; U's
  warnings for it are gone.
- **Lists and trees**: a type with one `box` of its own type (directly, or
  through a struct, an enum's value or an `Option` in a field) is dropped in
  a loop when that box is the last owning part of each node, which keeps
  the declaration order; otherwise, and for a tree, by recursion (depth =
  height or length, which matters on bare metal's small stack).
- **C**: no owner crosses to C. Memory C allocated must never become a Kl
  owner (`as box T`): keep it raw and give it back with `c.free`.
- **Tooling**: hover on a local says where it is dropped ("dropped at the
  end of its block (line 14) and at the `return` on line 9", or "moved on
  every path: never dropped automatically"); lldb's `next` stops on a closing
  brace that drops, and `step` there goes through klc's `drop<T>` helpers
  into the `Drop` of a local whose own type has one (a part's `Drop` may be
  stepped over: a breakpoint on `Drop<T>.drop` always stops); `forget` has
  hover, signature help and completion, `#[allow(all_zero_drop)]`
  completion; the VS Code extension (0.8.0) highlights `drop` and `forget`.
- **Programs from before A**: none of the repository's programs is refused,
  but a program of yours may be, where the drop would free or run
  something still in use (Rust refuses each too, and each error says what
  to change): a view
  that outlives its owner's block or `match` arm, a view of a temporary
  kept past its statement (through a call, assigned to a `var`, of a
  method's temporary receiver), a `defer` reading a view of a variable
  declared after it, a part moved out of a value with a `Drop`
  (E0509), a view of a top-level owner across a drop that runs a `Drop`,
  and a handler's drop that frees memory (`B = take(&A);` of two String
  globals). A program that made a second owner through a raw pointer (`r
  as box T`) now frees twice: `forget` one; one that stores through a view
  made from a raw pointer to C's memory drops garbage (klc warns at the
  view: store through the raw pointer, which drops nothing).
- **Known limitations**: the escape warning follows views only by their
  form (through view locals and calls, but not a view stored and read
  back); `alloc(T)` of a type with a `Drop` gives an all-zero value, which
  no warning reports; a `let` pattern of several names drops its `_` parts at the
  block's end; W's all-zero rule (Rust's semantics are left for later); a
  tree's drop recurses, and so does a list's whose box isn't its last
  owning part.

### Generic traits (I)

Milestone I (the plan's §28; the guide's chapters 6, 10, 11 and 12):
traits with type parameters, associated types and constants, `where`, and
the library they make possible: operators on your own types, conversions,
`Fixed` (I-a), and iteration, `Iterator` with `for` over a type of yours and
adapters (I-b). No program that compiled before changes meaning, or its IR
(tests/ir.sums).

```
use fixed;
use ops;

struct V2<T> { x: T, y: T }

impl<T: ops.Add<Output = T>> ops.Add for V2<T> {      // `a + b` on a V2
    type Output = V2<T>;
    fn add(self: Self, o: V2<T>) -> V2<T> {
        V2 { x: self.x + o.x, y: self.y + o.y }
    }
}

trait Bounded {
    let MAX: Self;                                    // an associated constant
}
impl Bounded for u8 { let MAX: u8 = 255; }

fn widen<T: From<u16>>(x: u16) -> T { <T as From<u16>>.from(x) }

fn mean<T>(a: T, b: T) -> T
where
    T: ops.Add<Output = T> + ops.Div<i32, Output = T>,
{
    (a + b) / 2
}

fn main() {
    let v = V2 { x: 1, y: 2 } + V2 { x: 10, y: 20 };
    let n: i64 = widen(7);
    print(v.x, " ", n, " ", <u8 as Bounded>.MAX, " ", mean(fixed.Fixed.ONE, fixed.Fixed.from(4)), "\n");
}
```

- **Generic traits**: `trait From<T>`, defaults (`Add<Rhs = Self>`), several
  `impl`s of one trait for one type told apart by the arguments;
  `Fx.from(x)`, `From.<u16>.from(x)`, `<T as From<u16>>.from(x)`.
- **Associated items**: `type Item;` with bounds, projections (`T.Item`,
  `Self.Item`, `<T as Trait>.Item`), equality bounds (`It<Item = u8>`),
  constants `let MIN: Self;` with defaults and inherent ones (`impl Fixed
  { pub let ONE: Fixed = ...; }`).
- **`where`** on functions, methods and `impl`s, on a parameter, a
  projection or any type holding a parameter.
- **Coherence**: the orphan rule's third case (an `impl` may be in the
  module of a struct or enum among the trait's arguments); overlap is
  decided by unifying the headers; no blanket `impl`s.
- **Operators** (lib/ops.kl): `Add` ... `Shr`, `Neg`, `Not`, every
  `...Assign` and `Index`/`IndexMut`; klc's own types keep their built-in
  operations; operands are consumed; `+=` needs `AddAssign`.
- **Conversions**: `From`, `Into`, `TryFrom`, `TryInto` in the prelude
  (`Into` and `TryInto` follow from the others, also under `where U:
  From<T>`), Rust's lossless number
  conversions, `TryFrom` between integer types (`num.TryFromIntError`),
  and `?` converting a differing error with `From`.
- **`Fixed`** (lib/fixed.kl): a Q16.16 number with integer instructions
  only, printed as the shortest decimal that reads back (a tie to even);
  examples/fixed_vs_f64.kl renders one Mandelbrot picture with both.
- **Iteration** (I-b; the prelude's `Iterator`, lib/iter.kl): `impl
  Iterator for Fib { type Item = u64; fn next(var self) -> Option<u64> {
  ... } }`; `for x in it` moves an iterator in, `for x in &it` advances one
  in place, `for x in b` takes a box of one, each item the body's (dropped
  at the pass's end unless moved, the rest with the iterator on `break`,
  `return` and `?`); the consumers `count`, `last`, `nth`, `sum`,
  `product`, `max`, `min` and the adapters `enumerate`, `zip`, `chain`,
  `take`, `skip`, `step_by`, `peekable` (none that take a function: no
  closures); `iter.Sum`/`iter.Product`, klc's for every number type and
  lib/fixed.kl's for `Fixed`; ranges are iterators (`let t: i64 = (1..=10).sum();`), and
  `into_iter()` consumes a `[dyn]T` or `box []T`. An iterator is never
  `Copy`. Handlers check iterator calls per instance.
- **Monomorphization ends**: polymorphic recursion the check sees is
  refused as before, and growth it doesn't (through a call on a type
  parameter, or associated types) stops at 32 levels of nesting, 128
  instances of one function deep, or 400,000 cost units (expressions, plus
  8 per instance); programs without such recursion are never limited.
- **Tools**: the language server, `klc doc`, `klc fmt` and the debugger
  (`b ops.Add<V2<i64>,V2<i64>>.add`) know the new forms; Vim and VS Code 0.9.0.
  The review's fixes (plan §28.20, VS Code 0.9.1): hover, go to
  definition, references and rename of associated types and constants;
  hover and definition of what an operator, `+=`, `g[i] = v`, a converting
  `?` and `x.into()` run; completion of inherent and associated constants,
  projections' types, `<T as ` and `where`; signature help with the
  trait's arguments; the missing-items, `impl Into`, `AddAssign` and
  qualified-form fixes; `klc doc`'s `ops` and `num` pages, every `impl` on
  a type's page with its associated values, inherent constants with their
  type and the built-in conversions' table; a program's own `ops.kl` named
  in the errors that need klc's.
  I-b (VS Code 0.10.0): hover and go to definition of a `for`'s `in` (the
  `next` it calls), `Item = ` completion, `step` from a `for` into `next`
  (`Iterator<Fib>.next`), klc doc's `iter` page.
- **Tests**: tests/run/gtraits_*.kl (I-b: gtraits_iter, gtraits_iter_sum,
  gtraits_iter_copy, gtraits_compose_iter, gtraits_iter_shadow, with their
  Rust twins' output), fixed_basic.kl; tests/fail/gtraits_*; tests/debug/iter;
  the guide's chapters 10 to 12.

### Closures (J)

Milestone J-a (plan §30), Rust's closures: `|x| x + 1`, `|x: i64, y|
-> i64 { ... }`, `move ||`, and the bounds `Fn(A) -> R`, `FnMut(A)`,
`FnOnce() -> R`. A closure is a struct of what it captures, made by klc,
and a function of its body (`main.{closure#0}`), called directly: nothing
on the heap, no runtime. It copies a small `let`, views a `var` (and an
owner it reads), and moves what its body moves; `move` copies or moves
everything. One that holds a view is a *view closure*, second-class like a
tuple holding a view: it can be given to a function that only calls it
(klc works out which `Fn`-bounded parameters are only called, and which
result parameters may be `()`), never kept. A capture-free closure is a
`fn` value. The guide's chapter 7.
- **The library** (J-b): `Iterator`'s methods that take a function, the
  adapters `map`, `filter`, `filter_map`, `take_while`, `skip_while`,
  `map_while`, `inspect`, `flat_map`, `scan` (lib/iter.kl's `iter.Map`,
  ...) and the consumers `for_each`, `fold`, `reduce`, `any`, `all`,
  `find`, `find_map`, `position`, `max_by_key`, `min_by_key`, `max_by`,
  `min_by`, on ranges too; `Option`'s and `Result`'s `map`, `and_then`,
  `filter`, `ok_or`, `unwrap_or_else`, `map_err`, ... (built in, lazy);
  `sort`, `sort_by`, `sort_by_key` and the `sort_unstable` names on what
  lends a writable slice (lib/slice.kl: stable, in place, no heap, `str`
  elements too) and `retain` on a `[dyn]T`; `fetch_update` on the
  atomics. Every one is found after every trait's method of its name, so
  a program's own `map` keeps its meaning. The consumers, combinators and
  sorts take closures that hold views; a lazy adapter keeps its closure,
  and since V-a (below) is then a view itself.
  klc loads the library's Kl code only for a program that names one of
  its methods (plan §30.7). The guide's chapters 5, 9, 12 and 19.
- **Tools**: hover shows a closure's type, kind and captures and whether
  a function only calls its closure; signature help, rename and
  references through captures, quick fixes (`move`, a `let` copy, `var f =
  f;`); klc doc marks call-only parameters; lldb shows a closure's
  captures by name in its body (VS Code 0.11.0).
- **Tests**: tests/run/closures_*.kl and closures_names/, closures_modules/
  (with Rust twins), tests/fail/closures_*.kl, tests/debug/closures,
  tests/lsp/closures, check/closures_tests.rs; a generated corpus of 532
  programs against rustc (plan §30.17). J-b: tests/run/closures_iter,
  closures_option, closures_sort, closures_atomic, closures_many,
  closures_lib_rewrites, closures_shadow_lib (with Rust twins),
  tests/hw/closures_irq_lib and closures_cycles, tests/fail/closures_lib,
  closures_option, closures_sort.
- **Fix CC** (plan §33): a closure is called as its body was made, at
  every instance: one made in a generic body with state or owners, that
  holds a view closure only at an instance, is called in place (through a
  view of itself), never on a copy (tests/run/closures_call_*.kl,
  closures_nested_template.kl; a generated corpus of 206 programs against
  rustc).
- **Fix OP** (plan §34): an operator, `+=`, `[]` and `?`'s `From` are
  checked as the method calls they stand for: a tuple, `Option` or
  `Result` holding a view is refused as their type argument, as
  `t.add(..)` refuses it (tests/fail/op_views*.kl, tests/run/op_values.kl;
  a generated corpus of 45 forms, each with its method-call twin and a
  Rust twin).

### Adapters that hold a view closure (V-a)

Plan §32: an instance of a generic struct or enum holding a closure that
holds a view (`(0..n).map(|x| x * scale)`'s `iter.Map<..>`, a program's
`Button<F>` given `|by| total += by`) is a view itself, second-class as a
tuple of views is: it lives in locals, parameters and temporaries, carries
its closures' loans until its last use, may be viewed (`&m`, `var self`
methods, `for x in &m`), and is never stored. A type parameter *admits
views* when its item only moves, calls, views and returns its values
(inferred, as call-only is, for functions', `impl`s', structs', enums' and
traits' parameters: `Iterator`'s methods and every adapter admit), and only
such a parameter may be given a value holding a view closure. An adapter
that owns (`v.into_iter().map(..)`) is moved and dropped as an owner; a
tuple, `Option`, `Result` or closure can't hold one beside a view. A call's
result that is a view through its type arguments carries the loans of the
arguments sharing a type parameter with it; a value carries the loans of
every closure type its type holds (Rust's lifetimes in the type). Hover and
`klc doc` (a function's "View parameters", in a program with a closure)
say which parameters admit views. The guide's chapters 6, 10, 12
and 21; tests/run/viewadapters_*.kl (with the design's probes' Rust
twins), tests/fail/viewadapters_*.kl, tests/lsp/viewadapters,
klk/viewparams.kl's tests; a generated corpus against rustc (plan §32).

### Tuples of views (TH)

Plan §31: a tuple's views are apart, as a call's view arguments are, so a
tuple holding two views of one place, one of them writable (`(s, n)` with
`s` a `str` of `*n`, `(x, x)`, `(get_mut(a, 0), a)`; an element given such
a view, `t.0 = s`), is refused where it is made, as Rust refuses it. Before
TH such a tuple compiled, and a function given it could replace the String
one element viewed through the other: a use after free. Elements taken out
of one tuple and put together again stay apart (`(t.1, t.0)`). The
guide's chapter 6 ("Tuples");
tests/fail/tuplehole_*.kl, tests/run/tuplehole_ok.kl, a generated corpus
against rustc (plan §31).

### Collect, the vector and `rev` (E)

Milestone E (plan §35), the three things Rust's iterators and `Vec` are
used for that were missing: `collect` and `FromIterator`, `rev()` as a
value with `DoubleEndedIterator`, and the vector's methods on `[dyn]T`.
No program that compiled before changes meaning; one that makes a `Chain`
changes its IR (not its output): `Chain` fuses each side as Rust's does
(plan §35.19, decided by Graham). The guide's chapters 3, 5, 6, 12, 19 and
21.
- **`collect` and `FromIterator<A>`** (prelude): `it.collect()` builds the
  type expected of it (a `let`'s, a parameter's, a field's, a function's
  result) or `it.collect.<B>()`; Kl never guesses it. klc implements the
  trait for `[dyn]T` (of `T`s) and `String` (of `String`s), and by rule for
  `Option<C>` and `Result<C, E>` with Rust's short-circuit (the values
  before the first `None` or `Err` pulled, nothing after; the partial
  collection dropped after the `Err` is made), nested too. A program
  implements it for its own types (`impl FromIterator<i64> for Bag`).
  The result owns nothing the iterator viewed, so an adapter holding a
  view closure (V-a) is collected and what it viewed is free after.
  `partition(p)` gives two `[dyn]`s and `unzip()` of pairs `([dyn]A,
  [dyn]B)`, with or without the result's type (Rust's needs one).
  Not targets: `box []T`, `()` in `Result<(), E>`, tuples, a `String` of
  numbers; an integer-literal range gives `i64`s, so `let v: [dyn]u8 =
  (0..5).collect();` is refused (`(0 as u8)..5` or `.map(|x| x as u8)`).
  `let v: [dyn]i64 = it.collect()?;` is accepted when the items' error type
  is the function's (Rust refuses it). A program's `from_iter` that keeps
  its iterator (in a struct with a `Drop`, a `box`, an array) can't be given
  an adapter holding a view closure, nor be used in an `Option` or `Result`
  target; a generic function collecting into `Option<C>`/`Result<C, E>`
  with a type parameter `C` is refused if any `from_iter` of the program
  keeps its iterator.
- **`rev()` and `DoubleEndedIterator`** (prelude: `next_back`, provided
  `rev`, `nth_back`, `rfind`, `rfold`): at a `for`'s top on a range `rev()`
  is the loop's adapter as before (its IR unchanged); anywhere else it is a
  value, `iter.Rev<..>` (`(0..5).rev().map(..).collect()`,
  `v.into_iter().rev()`). Ranges, `into_iter()` of a `[dyn]T` or `box []T`,
  `map`, `filter`, `filter_map`, `inspect`, `chain`, `peekable` and `rev`
  have it; a program's iterator gets it with an `impl`. Not `enumerate`,
  `zip`, `take`, `skip`, `step_by` (Rust needs `ExactSizeIterator`, which
  Kl lacks: refused with that note and the help "collect it first"), nor
  `take_while`, `skip_while`, `map_while`, `scan` (Rust's don't either), nor
  `flat_map` (yet). No `rposition`, `size_hint` or `len()` of iterators.
  `chain` fuses each side as Rust's (after `a` gives `None` to `next` it
  is never asked again; `b` likewise from the back); an exhausted side is
  dropped with the chain, where Rust drops it at that `None`.
- **The vector's methods**: `push(x)` (exactly `append(&v, x)`), `pop()`,
  `insert(i, x)`, `remove(i)`, `swap_remove(i)`, `truncate(n)`, `clear()`,
  `extend(it)`, `extend_from_slice(xs)` (`T: Clone`) and `reserve(n)`
  (`var v: [dyn]T = []; v.reserve(n);` is Rust's `Vec::with_capacity`). They
  need a writable `[dyn]` (a `var`, a field or element of one, a
  `*[dyn]T`): a read-only one is refused ("declare it with `var`"), a
  temporary too ("put it in a `var` first"; Rust accepts it). A bad index
  panics with Rust's message at the method's name, before anything
  changes. On a `[dyn]str`, `pop`, `remove`, `swap_remove` and
  `extend_from_slice` are refused; on a global `[dyn]T` only `push` and
  `reserve` work. D's borrow rules give Rust's conflicts (a view of an
  element across `push`, `extend` from an iterator viewing the array).
  Not in E: `with_capacity`, `reserve_exact`, `shrink_to_fit`, `drain`,
  `split_off`, `dedup`, `first`, `last`, `is_empty`, `contains`, an
  `Extend` trait. A String has all of them too, as a `[dyn]u8` (ST1; no
  `push_str`: `append(&s, t)`).
- **Handlers**: `push`, `insert`, `extend`, `extend_from_slice`, `reserve`,
  `collect`, `partition` and `unzip` allocate and are refused in an
  interrupt or `every` handler (with the heap messages, naming the library
  function the handler reaches); `pop`, `remove`, `swap_remove`, `truncate`
  and `clear` of a `[dyn]` of numbers and a range's `rev()`, `next_back`
  and `rfold` work. On bare metal `collect` and `push` grow by doubling
  from 4, up to twice the final size while growing: `reserve` first.
- **Names and loading**: E's methods are found after every method of the
  program's (its own `collect`, `rev`, `push`, `pop` keep their meaning); a
  program's own item named `FromIterator` or `DoubleEndedIterator` hides the
  prelude's. klc loads E's library code (lib/prelude.kl's `//# collect`
  region, lib/iter.kl, lib/slice.kl) only for a program whose own files name
  one of E's names; `push`, `reserve` and `for i in (0..n).rev() {` load
  nothing.
- **Tools**: VS Code extension 0.12.0 highlights `FromIterator` and
  `DoubleEndedIterator`; completion of the vector's methods and of
  `collect`, `partition`, `unzip` and `rev` (only where the iterator goes
  backwards), hover on `collect` saying what builds the target, signature
  help in `v.insert(`, go to definition to lib/slice.kl or the prelude;
  lldb shows `iter.Rev<..>` values.
- **Tests**: tests/run/collect_basic, collect_option_result, collect_views,
  partition_unzip, rev_ranges, rev_adapters, rev_user, chain_fuse,
  dyn_methods, dyn_str, dyn_reserve, dyn_handler; tests/fail/collect_fail,
  rev_fail, dyn_methods_fail, dyn_handlers_fail, unzip_fail; tests/debug/
  collect; the guide's chapters.

### Trait objects (Y)

Plan §36: `box dyn Tr` (an owner), `*dyn Tr` and `*const dyn Tr` (views),
each a fat pointer: the value's address and its type's vtable (drop, size,
align, then a slot per method a trait object can call, supertraits first;
a slot is filled only when the program calls it, so a bare-metal program
pays only for what it uses). `box e` puts any value on the heap; a `box
S`, `*S` or `*const S` becomes a trait object where one is expected (a
`let`, an assignment, an argument, a return, a field, an element, a
branch, `Some`, `append`) or by `as`; a closure under `box` takes its
signature from an expected `box dyn Fn(..)`. Object safety is Rust's with
`where Self: Sized` implied on each method a trait object can't call
(generic ones, constructors, `Self` in a parameter): the trait stays
`dyn`, the call is refused. `self: Self` methods take the value through a
`box dyn` (a state machine's `state = state.step(x)`). A `box dyn Fn`,
`FnMut` or `FnOnce` is called as a closure (stored callbacks, tables of
handlers); a `box dyn Iterator<Item = T>` is an iterator (returning an
adapter chain); a `*dyn FnMut` or `*dyn Iterator` may view a closure or
adapter that views a variable, carrying its loans, and a `*dyn FnMut` or
`*const dyn Fn` may be given to a generic function that only calls its
`F`. Printing goes through the trait's `Display`/`Debug` when it has
them, else `<dyn Tr>`; `==`
compares addresses; `clone`, `*b` and `free` are refused. A call through a
trait object in a handler, or a print of one, is checked against every
function its slot can hold. lldb shows the value behind one (through the vtable's debug
information); the language server completes `dyn` traits and trait
objects' methods. The guide's chapters 6, 7, 10, 11, 12, 16, 19, 21 and
22; tests/run/dyn_*.kl (with Rust twins), tests/fail/dyn_*.kl,
tests/hw/dyn_switches.kl and examples/dyn_switches.kl (a callback table of
switch handlers, the board demo), tests/hw/dyn_irq.kl, dyn_cycles.kl,
tests/debug/dyn, the suite's tests; a generated corpus against rustc.

### View structs (V-b1)

Plan §37: a struct or enum marked with one lifetime on its declaration
(`struct Lexer<'a> { src: str, pos: i64 }`, `enum Tok<'a> { Word(str) }`,
`struct Window<'a, T> { data: []const T }`; Rust's spelling, written
nowhere else) is a *view struct*: its `str` fields may view text it
doesn't own and its fields may be views. It is a view itself (it lives in
locals, parameters and temporaries, never stored), carries the loans of
what it holds, and may be viewed (`&lx`, `self`, `var self`): such a view
carries the struct's place loan and its *held* loans, and a method's view
result views what the struct holds (a copy or a view made through it,
decided from the body by a fixpoint) or, otherwise, the struct itself.
Through a view a view field takes only a static value or a copy of the
same field resliced (`self.src = self.src[n..]`); read-only is deep through
one; its drop uses its views when it runs a `Drop`. `for x in &v` gives a
view of each element of an array, `[dyn]T` or `box []T`, writable only
when the body writes through `x`; a view struct's `impl Iterator` may have
`type Item = str`, used by `next` and `for`. Unmarked structs keep their
static `str`s, with a help (and a fix) naming the mark where a view is
refused. Hover says what is a view struct and what a method's result
views; `klc doc` shows the mark and a "view struct" badge. The guide's
chapters 5, 6, 8, 12 and 21; tests/run/viewstructs_*.kl and
tests/fail/viewstructs_*.kl (the design's probes, with their Rust twins'
verdicts), tests/lsp/viewstructs, tests/debug/viewstructs,
the suite's tests; a generated corpus against rustc (plan §37.28).
Borrowing iterators in generic code (`xs.iter()`, V-b2) are not yet.

### Named lifetimes (LT1)

Plan §38: a function's or inherent method's signature may name lifetimes,
as Rust does: `fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a>`,
`*'a T`, `*'a const T`, `[]'a T`, `[]'a const T`, `str<'a>`, `Lexer<'a>`,
`'static` and `'_`, with `'b: 'a` bounds (and `T: 'a`, read for a view
given to `T`). A
result of lifetime `'a` keeps borrowed the arguments of lifetime `'a`,
and the body may return only views of those. A struct or enum has one
lifetime, nameable in its fields and in `impl<'a> Lexer<'a>` (or `impl
Lexer`, which binds it). Unwritten lifetimes follow Rust's elision as Kl
reads it: one candidate parameter, the receiver of a method among
several, a view struct's held lifetime when the body returns only what it
holds, `'static` with none. Lifetimes in a trait's methods, `+ 'a` on a
trait object but at the top of a parameter or result, `*str<'a>` below
the top of a signature's type and a global's type are "not yet". Setters
store another value's views through a view when its lifetime outlives the
place (`fn reset(var self, t: str<'a>)`), and every direct caller follows
the store (milestone LT1+). A program's own generic functions, structs, enums and `impl`s take
read-only views as type arguments (`id(s[0..2])`, `Pair<str>`,
`put<T>(v: *[dyn]T, x: T)`): each such instance is checked as if written
for that type, and its callers route by its signature, a type parameter's
views as one lifetime (milestone LT2u). The guide's appendix A
(Lifetimes) and chapters 10 and 21; tests/run/lifetimes_*.kl, lt2u_*.kl and
tests/fail/lifetimes_*.kl, lt2u_*.kl. **LT2x** (§38.36):
a body's `box dyn` may hold a view struct or view closure (its bound
inferred), a signature may write `box dyn Tr + 'a`, and a
`[dyn]str`/`[N]str` local may hold strs that aren't static; each such
value stays in its function (guide chapters 6 and 11; tests/run/lt2x_*.kl,
tests/fail/lt2x_*.kl). **LT2w** (§38.38): `iter_mut()`
goes through klc's adapters and consumers (`v.iter_mut().map(..)`,
`enumerate`, `filter`, `for_each`, `max_by_key`, ...), and over a view
struct's elements; only `iter_mut()`'s writable views pass (guide chapter
12; tests/run/lt2w_*.kl, tests/fail/lt2w_*.kl).

### Not yet

Interrupts under Linux are limited to `every`
(any number of them; §5 of the plan).

## klc on the board (K6)

klc also runs on the board's Linux, so a program can be written and
built there:

```
klc build hello.kl && ./hello
klc run hello.kl                  # build for the board and run
```

**Building it** (on the PC): `tools/build-board-klc.sh [OUTDIR]` cross-builds
klc and klc-tools for the board's Linux (static executables) into OUTDIR
(default `build/board`) with the PC's Kl klc (`build/klc`; `KLC`
overrides): `klc build --target klausscpu-linux klk/main.kl` and
`klk/tools.kl`, linked by klausscpu-runtime's `linux/rustc/klausscpu-clang`.
No Rust is needed (SH6h; before it, cargo cross-built the Rust klc, now retired). Copy
both files into one directory on the board's PATH: `klc fmt`, `doc`, `lsp`,
`gen-board` and `test --doc` run klc-tools from klc's directory.

**Self-contained.** The runtime (runtime/klrt.c) and the libraries
(lib/*.kl) are compiled into klc and klc-tools (klk/libtext.kl), and no
path of the PC is (the PC's and the board's IR of klc are the same), and each build
writes the runtime to a temporary directory for clang, so klc needs no
source tree, on the board or the PC. That directory (and `klc run`'s
executable, inside it) is always new and private (mode 0700), so on the
board's shared /tmp another user can't plant files or symlinks in it.

**What it runs.** klc knows it is on the board because it was built for
KlaussCPU (`std::env::consts::ARCH`); `KLC_HOST=klausscpu-linux` makes the
PC's klc behave the same way, for tests.
- **klausscpu-linux**, the default target as on the PC, is then the
  machine itself. klc runs the board's own clang, `clang` from PATH
  (/opt/llvm/bin, on PATH in login shells; `KLC_CLANG` overrides), which
  targets the board's Linux and its sysroot by default. Programs are
  linked static, as from the PC. Each build compiles the runtime too
  (about 1100 lines of C), so on the board's 100 MHz CPU expect several
  seconds (not measured yet).
- **C files** (`klc build main.kl helpers.c`) are compiled by the same
  clang, the board's, for klausscpu-linux, and with the kit's picolibc
  headers for bare metal (whose `-l m` takes the kit's libm.a).
- **klausscpu-none** (bare metal) needs klausscpu-runtime's start-up code
  and picolibc, which the board doesn't have. Without them klc says so
  and how to get them. build-board-klc.sh also makes
  `klc-baremetal-kit.tar.gz` (1.4 MB): klausscpu.ld, mmio.h, the four
  C files of src/ that klc compiles, and picolibc-install's headers and
  libc.a, laid out as in the checkout. Unpack it on the board and set
  `KLC_KLAUSSCPU_RUNTIME` to its directory (relative or absolute); clang
  and ld.lld come from `KLC_CLANG`'s directory, else that of the `clang`
  on PATH, else /opt/llvm/bin (`KLAUSSCPU_LLVM_BIN` overrides).
- **x86_64-linux** isn't available on the board (there is no x86_64
  toolchain): an error. `--emit-ll` still writes the IR for any target.
- `klc run` builds for the machine klc runs on: x86_64-linux on the PC,
  klausscpu-linux on the board, arm64-macos on a Mac.
- `KLC_HOST` (`x86_64-linux`, `klausscpu-linux` or `arm64-macos`) is for tests only;
  any other value is an error.

**Testing it.** `tests/board-native.sh` builds klc for the board and a
tarball, `target/kl-native.tar.gz`: klc, the bare-metal kit, eleven test
programs from tests/run and tests/hw with their expected output, and a
`check.sh` that builds each one with the board's klc, runs it and
compares, then checks `klc build hello.kl && ./hello`, `klc run`,
`--emit-ll`, a compile error's message, the x86_64 and bare-metal errors
and a bare-metal build with the kit (DIR must be new, or one it made
before, since it is replaced; the tarball's files are owned by root):

```
tests/board-native.sh
scp target/kl-native.tar.gz root@board:/data/
ssh root@board 'cd /data && tar xzf kl-native.tar.gz && sh kl-native/check.sh'
```

## klc on a Mac (Apple silicon)

klc builds itself on a Mac (Apple silicon) from a clean checkout, and makes programs for it
(`arm64-macos`). It needs Apple's command-line tools (`xcode-select --install`: they have clang and
python3) and nothing else; xz isn't needed. It was tested on macOS 27.3 with Apple clang 21 (Xcode 27),
and on no older version: an older clang may not read the seed's bitcode, and `bootstrap/build.sh` then
says so (`clang --version` gives yours).
Tasks were tested with Apple clang 21 only: finding a stack overflow relies on its `probe-stack` for arm64.

```
bootstrap/build.sh                          # build/klc and build/klc-tools, from the seed (about 2 minutes)
build/klc run prog.kl                       # build for the Mac and run
build/klc test prog.kl                      # its `test fn`s, on the Mac
build/klc build prog.kl --target arm64-macos -o prog
build/klc build prog.kl                     # for the board's Linux, as on every machine
```

- **Plain `klc build` makes a program for the board** (klausscpu-linux), on a Mac as on the PC.
  That needs a KlaussCPU clang: the klausscpu-runtime and klausscpu-llvm checkouts beside kl's, or
  `KLC_KLAUSSCPU_CLANG`. Without one klc says so, and names `--target arm64-macos`.
- **The clang** for `arm64-macos` is `clang` on PATH, else /usr/bin/clang; `KLC_CLANG` overrides.
- **The seed** (bootstrap/SEED) must have a part for the Mac: `bootstrap/build.sh` says when it
  has none. `bootstrap/reseed.sh`, run on the PC, makes one for all three targets.
- **VS Code**: `editors/install-vscode.sh`, then see "On a Mac" in editors/vscode/README.md
  or the guide's chapter 22.
- **What macOS hasn't**: `--mmio linux` (the board's driver; `mock` is the default there), and
  `ulimit -v`: the memory ceilings of the build and the tests are only for Linux.
- **The tests** (they need cargo for the suite; nothing is downloaded):

```
klk/tools/gates.sh                          # the gates that make sense on a Mac; the others say why not
cargo test --release --offline --manifest-path tests/Cargo.toml --no-fail-fast
```

  tests/macos-skip.txt lists the programs left out on a Mac, and tests/expect/arm64-macos.txt holds
  the stored answers that are a Mac's own.

## Debug information

`klc build -g` (also `klc run -g`) puts DWARF debug information in the
program, for every target: a subprogram per function, a line and column
for each statement and expression (so lldb steps by line), the locals and
parameters (each block, `match` arm and `for` loop is a lexical block, so
a shadowed name shows the right variable), the top-level variables, and
the types. With `-g` the default optimisation level is `-O0`; `-g -O2`
works too (variables are then "not available" where their values aren't
live). Without `-g` the IR is exactly what it was (tests/ir.sums).

How Kl's types look to the debugger (klk/debuginfo.kl; the debugger reads
them as C types): integers, `bool` and pointers by their Kl names
(`i64`, `*Point`, `box Node`); `str`, slices and `box []T` as structs
`{ ptr, len }`; `[dyn]T` and String as `{ ptr, len, cap }`; structs and
arrays as themselves; a C-like enum as an enumeration (lldb prints
`Green`); a tagged union as `{ tag, payload }`, the tag an enumeration of
the variants and the payload a union of one struct per variant (`_0`,
`_1`, ...). editors/vscode/lldb/kl_lldb.py adds lldb formatters: text for
`str` and String, elements for slices and `[dyn]T`, the active variant of
a tagged union (`Rect(6, 7)`), numbers for `u8`/`i8`:

```
$ klc build -g prog.kl --target x86_64-linux
$ lldb prog
(lldb) command script import editors/vscode/lldb/kl_lldb.py
(lldb) b prog.kl:12
(lldb) r
(lldb) frame variable
```

A breakpoint on a function's name (`b Counter.bump`) stops at its first
statement, after the parameters are stored (their stores carry no line,
as clang's: milestone X), so `frame variable` shows them.
Kl's `main` is the DWARF function `main` (symbol `kl.main`); the C `main`
that calls it is marked artificial. Bare metal (`--target klausscpu-none`)
debugs on klausscc's gdbserver (`klausscc --input prog.elf --gdbserver
1234`, then lldb's `gdb-remote 1234`) and a klausscpu-linux program with
lldb-server on the board; see the guide's chapter 22 and klausscpu-runtime's
DEBUGGING.md.

## Formatting (`klc fmt`, Z)

`klc fmt` gives Kl one layout, gofmt's way: it fixes indentation (4
spaces per block level, one level for lines inside open brackets and for a
statement's later lines), the spaces between tokens, blank lines (at most
one in a row, none at a block's or the file's start or end) and brace
placement (a `{` starting a line joins the line before), removes trailing
white space (not inside comments or strings), makes CR LF into LF (not
inside strings) and ends the file with one newline. It keeps the author's
line breaks (no wrapping or joining: `if a > b { return a }` stays on one
line), every comment where it is (a trailing comment's column when it was
aligned), and a `device`'s aligned register columns. The guide's chapter
22 has the rules for the user, plan §17 the decisions.

```
klc fmt FILE... | DIR...       rewrite in place (a DIR's .kl files, recursively; not hidden or cache dirs)
klc fmt --check PATH...        list what would change; exit 1 if anything would
klc fmt --diff PATH...         show it as a unified diff; exit 1 if anything would
klc fmt --stdin                standard input to standard output
```

- **Safety**: it works on tokens (klk/klfmt.kl): the lexer's tokens are
  written again, each spelt as it was, with canonical white space; the
  parser only refuses a file with syntax errors (left alone, errors
  shown) and tells a few tokens apart (a prefix `-`, type arguments'
  `<>`). Before anything is written the result is lexed again: its tokens
  (kind and text) and comments must be the input's, in order, or klc fmt
  reports an internal error and writes nothing. Files are replaced through
  a temporary file (created exclusively, synced) renamed over them; a
  symbolic link's target is the file replaced; a file with other hard
  links is rewritten in place (not atomic); read-only files, missing
  paths, unreadable directories and non-regular files are reported (exit
  status 1) and the rest is done. A lone CR line ending is refused.
- **Line endings**: `klc fmt` writes LF; the language server keeps a CR LF
  document's CR LF.
- **Idempotent**: formatting a formatted file changes nothing.
- **Editors**: the language server answers `textDocument/formatting` and
  `rangeFormatting`, so VS Code's Format Document, Format Selection and
  `editor.formatOnSave` work (extension 0.4.0).
- **The repository is formatted**: the suite checks every .kl file and
  every Kl fence of the guide with `klc fmt --check` (tests/suite.rs
  `fmt_repository`).
- Tests: tests/suite.rs (the fmt jobs: tricky inputs, every .kl file and
  guide fence, `fmt_cli`, the command line), the stored answers in
  tests/expect (fmt's own and its mutants'); tests/lsp (`formatting`);
  editors/vscode-test (Format Document and Selection);
  tests/board-native.sh (the board's klc).

## Reference pages (`klc doc`, G)

`klc doc FILE.kl` writes HTML reference pages from doc comments: `///`
documents the item below it (a function, struct, field, enum, variant,
constant, variable, method, device or register), `//!` lines at the top of
a file its module. Both are Markdown (paragraphs, code spans, fenced code
blocks coloured as Kl, lists, emphasis, http(s) links; any HTML in them is
escaped). A code span naming an item links to it.

```
klc doc FILE.kl [-o DIR] [--private]       DIR (default kldoc): index.html, a page per module, builtins.html, sources
klc doc --lib [-o DIR] [--private]         klc's libraries (lib/*.kl) and the built-ins
klc doc ... --fragment OUT [--source-url URL]   one HTML fragment (the guide's appendix E)
klc test --doc (FILE.kl | --lib)           build and run the doc comments' Kl examples
```

- It documents the `pub` items of FILE.kl and every module it uses, klc's
  libraries included (`--private`: every item; never `test fn`s or
  handlers), each with its signature (types linked), its doc comment and a
  link to its line in a source page; a type's methods under it, its trait
  implementations and (milestone X) "Automatic", the prelude's traits it
  has without an `impl`, from the checker's own rules (the declarations
  are resolved; the program isn't otherwise type-checked); devices as
  register tables (lib/board.kl's page is the board's register map).
  The program must parse and its modules be found.
- Every page is self-contained (style sheet, script, logo inside; nothing
  fetched) and has a sidebar and a search box. The look is the guide's.
- Examples: a fence with no language or `kl` is Kl. `klc test --doc`
  builds each as a program for this machine (one without `fn main` is the
  body of one; a module's gets `use MODULE;`) and runs it: it passes if it
  exits with 0. `kl no_run` is only built; `kl fragment` (or `ignore`) and
  other languages aren't compiled.
- The built-ins' descriptions are a table in klc (klk/docb.kl).
- `tools/build-guide-html.py` adds `klc doc --lib --fragment` to the guide
  as appendix E, "Library reference".
- Tests: tests/suite.rs and the stored answers in tests/expect (Markdown's
  edge cases and escaping, the
  colouring, every library item documented and every library example
  checked, every link of the library pages), tests/doc/mod.rs (the sample
  program tests/doc/sample: items, anchors, links, --private, the
  fragment, errors; `--lib`; every link of every page; klc doc on every
  program of the repository; klc test --doc), tests/board-native.sh.

## The language server (`klc lsp`)

`klc lsp` serves the Language Server Protocol on stdin and stdout, for
editors (editors/vscode starts it; any LSP client can). Every change of a
document runs klc's whole front end on its text, the ownership and borrow
checks included (about 3 ms for 1000 lines in a release build), with
klk/ide.kl recording what the checker resolves. It gives:
- diagnostics on open, change and save: klc's errors and warnings, a
  note with a place as relatedInformation, one without appended to the
  message (`= note: ...`);
- hover: a local's or top-level variable's type, a function's signature,
  a struct, enum or variant, and for registers the access mode, value
  width, address and attributes from the device declaration (fields with
  their bits and types); for a built-in, its signature and description
  from klc doc's table (klk/docb.kl, milestone G); else the type
  of the expression under the cursor;
- go to definition and find references for functions, structs, fields,
  enums, variants, locals, constants, devices, registers and register
  fields (a module's items open in its file; a built-in library's, `use
  board;`, from a copy in `~/.cache/klc/lib/`);
- completion of the names in scope (the document's items, names brought in
  by `use m.{a}`, the modules), keywords and types, and after `.` a
  struct's fields (through pointers too), `len`/`cap`, an enum's
  variants, a device's registers, a register's fields and a module's
  `pub` items with signatures and `///` doc comments; after `use `, the
  .kl files next to the document and klc's libraries; in `use m.{`, m's
  items;
- document symbols: the document's own functions, structs and their
  fields, enums and their variants, devices with their registers,
  top-level variables, handlers (a generic item's detail has its type
  parameters and bounds);
- workspace symbols (`workspace/symbol`, milestone U's review): the
  functions, methods, structs, enums and variables of the open documents'
  modules (not klc's libraries) whose name contains the query, a generic
  item once, no instance;
- formatting (Z): `textDocument/formatting` and `rangeFormatting` give
  the edits `klc fmt` makes, one per changed run of lines (a range: the
  runs touching its lines, if those alone keep the document's tokens);
  none for a document with syntax errors;
- rename (L, klk/lsp_rename.kl): `textDocument/prepareRename` (the name's
  range and text, null off a name, an error saying why a name can't be
  renamed) and `textDocument/rename`, a WorkspaceEdit (`changes` by URI)
  over every file of the program, files that aren't open included, and
  for a module's item over every program and module that loads the
  module's file, directly or through other modules (every file with `fn
  main` in its directory and every open document analysed, an open one
  from its editor; at most 400 files). With the client's
  `documentChanges`, the answer is those, each open document with its
  version. Locals and parameters, functions and methods,
  structs, enums, fields, variants, top-level variables and constants, and
  labels; what is renamed is what the checker resolved, plus `impl T` and
  `use m.{x}` lists; strings and comments never. Refused with a message:
  built-ins, `Option`/`Result` and their variants, klc's libraries and
  their devices, `self`, `Self`, `main`, `extern fn` and `export
  fn` (the name is the C symbol), a program with a syntax error,
  a new name that isn't an identifier or is a keyword or built-in name,
  and clashes (an item of the module, a field or method of the type, a
  variant, a label around or inside, a local or item visible where the
  name is declared or used), and a name that also appears where the
  checker didn't look (after an error), named with that error. Then the
  program with the edits is checked again: no new error, and every name
  (an unknown one too) must refer to what it did. A module or a part
  (klk/lsp_rename_mod.kl, SELF_HOSTING_PLAN §170) is renamed with its file,
  a `rename` resource operation after the edits, if the client has
  `workspaceEdit.resourceOperations` with `rename`;
  `workspace/willRenameFiles` answers the same edits without it;
- signature help (L, klk/lsp_sig.kl): inside a call's parentheses
  (triggered by `(` and `,`), the signature, the active parameter and the
  `///` doc comment; the call is found in the tokens and the callee in the
  analysis, or in a probe with the call closed when the line doesn't
  parse. Functions, methods (the receiver not a parameter on `x.f(`),
  associated and extern fns, function values, variants, the built-ins
  (`print`, `format`, `os.eprint` as `values...`);
- quick fixes (L, klk/lsp_fix.kl): `textDocument/codeAction`, kind
  `quickfix`, for the diagnostics in the range: the fixes the checker
  attaches (klk/diag.kl `Fix`: `unsafe { }` around a call, `let` to `var`,
  `Option.` left out, `shared` added or removed, an unneeded `unsafe` or
  `export` removed, "did you mean", `m.x` for a module's item) and two the
  server makes (`use m;` for a module that exists, `pub` on another
  module's item), on a module's document too, never in klc's libraries.
  "Did you mean" suggests only names that fit the place (a value, a
  constant in a constant, a module or type before `.`, a visible method).

A refusal, or a failure inside one of the last three, is an error
response with a message; the server goes on.

Modules (`use NAME;`) are read from the open documents first, then the
disk, and every document is analysed again when any changes. A problem in
a module is published on the module's document when it is open (two
analyses' diagnostics with the same place, severity and message are one),
else at the `use` that brings the module in, each one, its message
starting with the place (`faulty.kl:4:5: ...`), and the place as
relatedInformation. A document without `fn main` is checked as a module
(no "no `main`" error), and, when an open program uses it, with that
program's other modules, for their devices: its diagnostics are then the
program's analysis's.

Positions are UTF-16, as LSP's default. The target decides some checks
(Linux allows only the whitelisted registers, `interrupt` is bare metal
only): `initializationOptions: {"target": "klausscpu-linux"}`, or
`workspace/didChangeConfiguration` with `{"settings": {"kl": {"target":
...}}}`; the default is x86_64-linux. tests/lsp/mod.rs drives a scripted
session over the protocol in the suite. The server's answers to the
sessions of tests/lsp, and to generated sessions, are stored (tests/expect/lsp-*.txt,
checked by klk/tools/lspgold.py); the gates' `props` and `applyfix` (klk/tools/sh6.py)
check renames, and apply every quick fix the server offers to the
repository's files and check the result again.

## Diagnostics

Errors show `file:line:col`, the source line and a caret, and compilation
continues past an error where it can (nesting more than 512 levels deep,
which would overflow klc's stack, is one error: "nested too deeply"): the parser resynchronises at the next
statement or item, and the checker marks bad expressions so that one
mistake isn't reported many times.

```
prog.kl:4:13: error: mismatched types for `+`: i32 and i64 (convert one with `as`)
4 |     let c = a + b;
  |             ^^^^^
```

## Compiler layout

klk/ARCHITECTURE.md says how the modules fit and where to start; each module's
first lines say what it does. In short:

```
klk/main.kl      klc's command line: build, run, test, check and the hidden dumps
klk/tools.kl     klc-tools' command line: fmt, doc, test --doc, gen-board, lsp
klk/pipeline.kl  runs the stages in order (the one place the commands are made of passes)
klk/diag.kl      source positions and diagnostics
klk/lexer.kl     source text -> tokens
klk/parser.kl    tokens -> syntax tree (recursive descent); klk/ast.kl the tree
klk/modules.kl   modules: finding and loading the files `use` names; klk/merge.kl merges
                 their items under their keys, `pub`, `use m.{a}`, qualified names
klk/collect.kl   top-level names: structs, enums, devices, function signatures, the
                 methods of each type (R); klk/names.kl the tables, klk/traits.kl type
                 parameters, traits and instances (U), klk/device.kl device
                 declarations, klk/attrs.kl attributes, klk/cabi.kl, cdata.kl C interop
klk/check.kl     type checking and local name resolution: ast -> hir (parts check_*.kl);
                 constfold.kl the constant evaluator; cover.kl (exhaustiveness), expand.kl, others
klk/hir.kl       the typed tree
klk/mono.kl      monomorphization: instances of generic code, what a build reaches (U)
klk/holders.kl   the static-str rule (D); graph.kl the control flow graph; moves.kl
                 moves; loans.kl loans of views: liveness, conflicts (D); drops.kl, flow.kl
klk/types.kl     Kl's types and their layouts (packed and explicit structs, H)
klk/lower.kl     hir -> LLVM IR text (machine.kl handlers and starts, debuginfo.kl `-g`,
                 cheader.kl `--lib` headers); the targets' triples and data layouts
klk/build.kl     runs clang and ld.lld with the runtime; the `--lib` archive
klk/klfmt.kl     klc fmt
klk/doc.kl       klc doc and klc test --doc: the documented items (G); dochtml.kl its
                 pages, docb.kl the built-ins' descriptions, markdown.kl comments' Markdown
klk/genboard.kl  klc gen-board: lib/board.kl from MMIO_MAP.md
klk/lsp.kl       klc lsp: the language server (lsp_*.kl: rename, signature help, quick
                 fixes and the rest; super.kl the supervisor); ide.kl what the checker
                 tells it (uses, types, scopes); json.kl JSON
klk/libtext.kl   the embedded libraries and runtime (made by klk/tools/libpin.py)
runtime/klrt.c  print, panics, the heap, [dyn]/String growth, the leak checker,
                the checked allocator (--checked), the Linux and mock register
                backends (the mock's devices, H), the cache operations (H), f64
                as text: printing, fixed places, parsing (N)
lib/board.kl    the board's devices (generated), lib/board.overrides its input
lib/*.kl        klc's other libraries (modules: display, uart, fmt, text, random, c, os,
                cpu: the CPU's intrinsics, H)
```

The generated IR keeps every local in an `alloca` (LLVM promotes them to
registers), handles structs, arrays, slices and tagged unions by address
and copies them with `llvm.memcpy`, and has no target-specific
attributes (except C calls, below): only the `target datalayout` and
`target triple` lines, and the register accesses (volatile loads and stores, or runtime calls),
differ between targets, and on bare metal the interrupt entries (module
asm) and the start-up code that installs them. A top-level variable is
the global `@kl.g.NAME`. Kl functions are `internal`; only the `main`
wrapper, the handlers' bodies (`kl_irq_body_N`, `kl_every_body`), the
calls of `extern fn`s and the wrappers of `export fn`s (`@NAME`, F) use
the C ABI, and only those carry `signext`/`zeroext`, `byval` and `sret`
attributes, as the target's clang does (the IR then differs between
targets there). A function value is a pointer to the `@kl.NAME` function, and
an indirect call passes arguments exactly as a direct call does. A method
is a function like any other (`@"kl::Point.len"`), its receiver the first
argument. A tagged
union is `%enum.NAME = type { tag, [k x iA] }`; a variant's values are
laid out in the payload area as the struct `{ T1, T2, ... }`. A `match`
is a chain of compares (LLVM makes a switch of it). `==` on values that
aren't scalars calls a generated `@kl.eq.N` function (a `memcmp` where
the layout allows), and `<` on strings and integer sequences a `@kl.ord.N`
one. A tuple is the struct `%"tuple.(i64, str)"`. A `match` with nested
patterns tests each arm's way down with branches (a value inside is read
only once what holds it matched). With several `every` handlers, each body
is `kl_every_body.K` (`kl_irq_body_0.K`); on bare metal `kl_irq_body_0` is
the dispatcher, and under Linux the runtime's `every_dispatch` calls the
bodies from the table `@kl.every.bodies` (milestone Q2).

## Tests

**Testing.** `klk/tools/gates.sh` is the merge gate. It runs, with
`build/klc` and `build/klc-tools` alone: the stored answers (below), klk's
own `test fn`s, the language server's stored answers, the frozen probes and
mutants, the debug checks, the fixed point and the suite. `--quick` thins
the corpus gates; `--only` and `--skip` pick gates; `--klc K` tests another
klc. It takes about an hour on a busy machine. It needs python3, the host
clang and, for its `suite` gate, a Rust toolchain with cargo (building klc
needs no Rust; the suite stays in Rust by choice). The suite alone (tests/suite.rs,
which also checks the guide and README.md; package `kl-suite`, the only Rust
package left, which builds no compiler) runs against `build/klc`, or against
another klc with `KLC`:

```
cargo test --release --manifest-path tests/Cargo.toml
KLC=/path/to/klc cargo test --release --manifest-path tests/Cargo.toml --test suite -- NAME
```

**Stored answers** (tests/expect; tests/expect/README says what each file
holds). klc's answers on the repository's programs are stored as text, so a
compiler is checked with nothing but itself. klk/tools/expect.py, unitgold.py,
lspgold.py and frozen.py share the options of klk/tools/gold.py:

- `--compiler K` checks K against the stored answers.
- `--update KEY...` stores what K gives for exactly those records, each
  change printed first. Use it after a change meant to alter an answer, once
  the printed differences have been read: it can store nothing else.
- `--update-all` stores the run's new records only (narrow the run with
  `--only` and `--match`). It is refused when a stored record would change
  or go, or when more than `--max-changes` (50) are new, unless `--force`.
  A blanket update can't bless a regression nobody read, so prefer
  `--update KEY`.
- `--against K0` takes a previous build's klc (main's, or the merge base's
  `build/klc`). Each job that differs is run again with K0 and with K in
  full mode, where the records keep the text they otherwise digest (the IR,
  the formatted output, the server's messages), and the two are shown as
  one unified diff: the change itself, not its digest.

- `tests/run/*.kl`: programs with their expected stdout (`// out:` lines),
  exit status (`// exit:`) and stderr substrings (`// stderr:`) in comments
  at the end. `// flags:` passes extra klc options (the heap tests use
  `--leak-check` and expect 0 allocations outstanding).
- `tests/hw/*.kl`: hardware programs, and `examples/*.kl`, the demos. They
  also give the mock's expected access log (`// mmio:`), initial register
  values (`// mock:`, `// switches:`), the emulator's expected device log
  (`// io:`), and the targets they are for (`// targets: x86 linux
  baremetal`, the default). tests/suite.rs's header lists every line.
- `tests/fail/*.kl`: programs that must be rejected; each `// error:` line
  is a substring of the expected diagnostics.
- `// c: FILE.c` lines name a program's C files (next to it), compiled and
  linked with it on every target (C interop, F).
- `// args:`, `// env:`, `// stdin:` (also `stdin-raw`, `stdin-repeat`, or a
  NAME.stdin file) give a program its arguments, environment and standard
  input (`{scratch}` is an empty directory per run, for files), and
  `// merged:` its stdout and stderr in one file (milestone S); the
  board's check.sh runs them the same way (tests/board-io.py writes the
  files).
- In `tests/run`, `tests/fail` and the examples, a directory with a
  `main.kl` is one program of several modules (main.kl and the files next
  to it); the guide's `kl module=NAME` blocks become such directories.
- `// klc-test: NAME.kl`: the file is tests, run with `klc test NAME.kl`;
  `// out:` is klc test's output (milestone P). `tests/klctest` holds
  samples for `klc test` itself, and the suite also runs `klc test` on
  each library with tests.
- `docs/guide/*.md`: the user guide. The suite compiles (and runs, where
  that means something) every code block in it: see `tests/guide/mod.rs` for the
  info-string grammar, and docs/guide/README.md.
- A program may run for at most 60 s (a `wait until` that never ends would
  otherwise hang the suite). The `every` tests use real signals on the PC.
- Every .kl file and Kl fence of the guide must be formatted (`klc fmt
  --check`, milestone Z): run `klc fmt` on a file before committing it.
  Files and fences with syntax errors (tests/fail, `kl fail`) are left as
  they are; `kl fragment` fences aren't checked.

The suite builds and runs every program for x86_64 at -O0 and -O2 (the
hardware ones against the mock), checks every fail test, builds every
program for klausscpu-linux when the KlaussCPU clang is present
(`KL_SKIP_KLAUSSCPU=1` skips that), and runs every program bare metal on the
klausscc emulator at -O0 and -O2 when klausscc
(`../klausscc/target/release/klausscc`, or `KLC_KLAUSSCC`) and the
bare-metal toolchain are there (`KL_SKIP_BAREMETAL=1` skips that), comparing
the UART output and the emulator's log of LED, 7-segment and RGB writes
(`--board-io-log`). `cargo test --release --manifest-path tests/Cargo.toml -- NAME` selects tests by file name.

Every x86_64 program also runs as a checked build (`--checked`, at -O0 and
-O2) and must behave the same (only the leak report may be added on
stderr), as must every bare-metal one at -O2 on the emulator, and each is
built checked for klausscpu-linux. `tests/checked/paths.kl` tries every
checked access path on freed memory (x86_64 and the emulator). And
`tests/ir.sums` records a hash of the IR of each program in tests/run,
tests/hw and examples for each target: the IR without `--checked` must
not change (after an intended change of the code generator,
`KL_BLESS_IR=1 cargo test --release --manifest-path tests/Cargo.toml -- ir.sums` rewrites the file; klk/tools/expect.py checks it too and `--update KEY` rewrites it).

Debug information (tests/debug/mod.rs; `cargo test --release --manifest-path tests/Cargo.toml -- debug`, with
klausscpu-llvm's build/bin or `KLAUSSCPU_LLVM_BIN`): every program also
runs as a `-g` build at -O0 and -O2 on x86_64, behaving the same, and
`llvm-dwarfdump --verify` accepts it (GNU ld's merging of a debug string
into the tail of a longer one, which the verifier reports for C as well,
is allowed); every program's `-g` IR verifies (`opt`) for all three
targets; and lldb debugs tests/debug/locals.kl, built for the PC and, on
klausscc's gdbserver, bare metal: a breakpoint by file:line, stepping
into a function and by line, and the locals (a struct, an array, a slice,
a String, a str, a `[dyn]`, a C-like enum and a tagged union, with and
without the formatters).

`tests/board.sh [DIR]` builds the run tests for the board (at -O2 and -O0)
into `DIR` (default `target/kl-board`) with a manifest of the expected
results and a `check.sh` to run there. It and tests/board-baremetal.sh build
with `KLC` if set, else build/klc (made by bootstrap/build.sh):

```
tests/board.sh
scp -r target/kl-board root@board:/data/
ssh root@board 'sh /data/kl-board/check.sh'
```

It includes the hardware programs (as `hw-NAME`) and the demos (as
`ex-NAME`) meant for Linux; they use /dev/klausscpu-mmio, so check.sh runs
as root. The `every` programs (run/every_*.kl and examples/every_counter.kl)
are among them; the `interrupt` programs are bare metal only. A program
marked `// board: manual` (examples/switch_watch.kl, which wants someone
flipping switches) is built but not run by check.sh; the directory's
MANUAL file lists them. `KL_CHECKED=1 tests/board.sh` builds the same
programs as checked builds (`--checked`) into `target/kl-board-checked`,
with the same expected results.
`tests/board-baremetal.sh [DIR]` builds the bare-metal demos, the
interrupt demos included, into
`DIR` (default `target/kl-board-baremetal`) with a MANIFEST and each
demo's expected UART output (`NAME.uart`); load one with `klausscc -i
DIR/NAME.elf -s -m` (it replaces Linux on the board until the next boot).
With `KL_CHECKED=1` they are checked builds (`target/kl-board-baremetal-checked`),
which end with a `leak check:` line.
`tests/board-native.sh [DIR]` tests klc running on the board (see "klc
on the board").

**A fast developer build** (SELF_HOSTING_PLAN §96). `klk/tools/build-tools.sh
--out DIR --fast` builds `klc` and `klc-tools` from this tree at `-O0`: about
7 s for klc against about 56 s at the default -O2. They run several times
slower (`klc check klk/main.kl` takes about 7 s against about 2 s), so the
pair is for edit-and-test only: small programs, tests/run, `expect.py
--compiler DIR/klc --match NAME`. Its BUILD-INFO says `build fast`, and
`klk/tools/gates.sh` and `fixedpoint.sh` refuse it: the gates and the fixed
point always take a klc built at -O2 (`bootstrap/build.sh`, or build-tools.sh
without `--fast`).

## Editor support

[editors/](editors/README.md): a VS Code extension (editors/vscode, plain
JavaScript, no build step) and Vim syntax files. The extension runs
`klc lsp` (above) for errors as you type, hovers, definitions, references,
completion, the outline, rename (F2), signature help, quick fixes (the
light bulb) and formatting (Format Document, Format
Selection, format on save: `klc fmt`); has a status-bar target picker, Kl: Build /
Run / Run (checked) / Run on board commands as tasks with a problem
matcher; and debugs through lldb-dap on the PC (`klc build -g`, launch),
on klausscc's gdbserver (bare metal) and on the board's Linux
(lldb-server over ssh). Install with `editors/install-vscode.sh`; the
guide's chapter 22 is the manual. `editors/vscode-test/run.sh` tests the
extension without VS Code, on gjs: its pure parts, and an end-to-end run
against a stub of the vscode API with the real klc, klausscc and lldb-dap
(the configurations it makes for the PC and the emulator, driven over
DAP). Vim has highlighting only; `editors/vim/README.md` shows LSP client
configurations for Neovim and vim-lsp.

**A checkout from before h2** (when klc was written in Rust and cargo built it as
`target/release/klc`): after pulling, run `bootstrap/build.sh`, then
`editors/install-vscode.sh` again if you use the extension (its kl-install.json may still
name the old klc: the extension warns, and runs `build/klc` in its place once built), and
delete the Rust klc's binaries, `target/release/klc` and `target/debug/klc` (target/ is
ignored by git, so the pull leaves them).
