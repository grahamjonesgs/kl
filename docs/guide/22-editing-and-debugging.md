# 22. Editing, building and debugging in VS Code

The `editors/vscode` extension makes VS Code a Kl IDE: errors and lints as you
type, hovers that show types and registers, go to definition, completion, an
outline, rename, signature help, quick fixes, formatting, build and run commands
for the PC, the emulator and the board, and source-level debugging on all three
targets. Three pieces of klc do the work underneath, and all work without VS Code:

- `klc lsp`, a language server: the editor sends it your text as you type,
  and it runs the whole compiler front end on it (types, ownership and
  borrows) and answers questions about it;
- `klc fmt`, the formatter: Kl's one layout, so nobody argues about
  spaces;
- `klc build -g`, debug information: the line of every instruction, the
  variables and the types, so lldb can stop on a line and show your locals.

## Installing

You need klc built, and for debugging klausscpu-llvm's lldb-dap (stock lldb-dap doesn't
know KlaussCPU) and VS Code's **LLDB DAP** extension (`llvm-vs-code-extensions.lldb-dap`,
from the marketplace; with Remote-SSH, on the remote host). On a Mac the steps are the
same, with Xcode's lldb-dap: see "On a Mac" below.

```sh
bootstrap/build.sh                 # klc, at build/klc (and build/klc-tools beside it)
editors/install-vscode.sh          # --dry-run shows what it would do
```

The script packages `editors/vscode` as `target/kl-language-<version>.vsix`,
recording where this checkout's klc is, and installs it with
`code --install-extension`. (Copying the folder into
`~/.vscode/extensions` by hand doesn't work: VS Code ignores an extension
it didn't install. For Remote-SSH, install the same `.vsix` in the remote
window with **Extensions: Install from VSIX...**.)
Then run **Developer: Reload Window** from the Command Palette. Run the
script again after pulling changes to the extension.

The extension finds its tools without settings when the checkouts sit side
by side, as on the PC: klc from the checkout the script ran from (or
`kl.klcPath`), lldb-dap from `../klausscpu-llvm/build/bin`, klausscc from
`../klausscc/target/release`. The settings (File > Preferences > Settings,
search "kl"):

| Setting | Default | What |
|---|---|---|
| `kl.klcPath` | `klc` | klc; `klc` means the one on PATH, else the installing checkout's (its `build/klc`) |
| `kl.restartOnKlcChange` | `true` | restart the language server when klc is rebuilt (with the default `kl.klcPath`) |
| `kl.target` | `auto` | the target for checking, building, running and debugging; `auto`: the machine klc runs on, and for Kl: Build the board's Linux, as plain `klc build` |
| `kl.lint` | `true` | `klc lint`'s warnings as you type (below, "Lints"); `false`: `klc check`'s alone |
| `kl.buildArgs` | `[]` | more klc arguments for every build: the program's C files and libraries (`["helpers.c", "-l", "m"]`; chapter 16) |
| `kl.runArgs` | `[]` | the program's arguments |
| `kl.board.host` | `root@192.168.68.59` | the board's ssh destination |
| `kl.board.sshKey` | `~/.ssh/klausscpu_board_ed25519` | its key (ssh runs in batch mode: no password prompts) |
| `kl.board.remoteDir` | `/tmp` | where programs are copied on the board |
| `kl.board.lldbServer` | `lldb-server` | lldb-server on the board |
| `kl.lldbDapPath`, `kl.klaussccPath` | empty | empty: found next to the checkout, else on PATH (for a Mac's own programs, Xcode's lldb-dap) |
| `kl.debug.port` | `1234` | the gdbserver port |

The "Kl" output channel shows what the extension runs and the language
server's messages; look there first when something doesn't start.

With the default `kl.klcPath` and no klc on PATH, the extension runs the
installing checkout's klc: `build/klc`, which `bootstrap/build.sh` installs,
and the server restarts when a new build replaces it. An explicit `kl.klcPath` is used, and
watched, as it is. If you installed the extension when klc was written in Rust (cargo's
`target/release/klc`), run `bootstrap/build.sh`, then `editors/install-vscode.sh` again, and
delete `target/release/klc` and `target/debug/klc`; until then the extension warns, and runs `build/klc` in the old one's place when it is built.

## Editing

Open a `.kl` file. The status bar shows the **target**; click it to change
it. The target matters to the checker, as it does to klc: under
`klausscpu-linux` only the registers the kernel driver allows may be used,
and `interrupt` handlers are bare metal only, so a program can be fine for
one target and wrong for another.

- **Errors and warnings** appear as you type, the ones `klc build` would
  give, ownership and borrowing included. A note that points somewhere
  ("`xs` is moved here") is a related location you can click; the other
  notes are part of the message.
- **Hover** over a name: a variable's type and whether it is a `let`, `var`,
  parameter or loop variable; a function's signature (a method's with its
  receiver as written: `fn Point.len(self) -> i32`); a struct's fields; an
  enum's variants and their tags. Over a register (`Board.leds`): its access
  mode and width as declared (`RW u16`, `W u16, R u32`), its address, its
  attributes (`linux`, `consuming`, `shadowed`...) and a table of its fields
  with their bits and types; over a field (`Board.switches.sw3`), its bits,
  its type and whether it can be written. Over any other expression, its
  type. An item's `///` doc comment comes with it.
- **Drops** (chapter 6): hover on a local that owns memory says where it is
  dropped: "dropped at the end of its block (line 14) and at the `return` on
  line 9" (for an `if let` or `while let` binding, "at the end of its `if
  let` block"), or "moved on every path: never dropped automatically". `forget`
  has hover, signature help and completion as `drop` has, and the editor
  extension (0.8.0) highlights both as built-ins.
- **Go to definition** (F12) and **find references** (Shift+F12) work for
  functions, methods (from a call `p.len()` or `Point.new(...)`), structs
  and fields, enums and variants, locals, constants,
  devices, registers and register fields. A module's items (chapter 13) open
  in the module's file, and the registers of `use board;` in a read-only
  copy of klc's built-in `lib/board.kl`.
- **Go to implementation** (Ctrl+F12, chapter 11): on a trait (its
  name, a bound, an `impl` header) it lists every `impl` of it, and the
  `#[derive(...)]` of each type that derives it (`PartialOrd`, `Ord`); on
  one of a trait's methods (in the trait, or at a call `t.area()` in
  generic code) each `impl`'s method; at a call on a known type
  (`s.area()`, `Shape.area(&r)`) the method that answers it: the
  `impl`'s, the trait's provided body, or the derive; on a method's name
  in an `impl`, the trait's declaration of it. Go to definition on a call
  of a known type goes to the `impl`'s method (or to the trait's
  declaration when its provided body answers, or Kl itself, as for
  `x.max(y)` on an `i64`), on a bounded `t.area()` in generic code to the
  trait's declaration, and on a prelude trait (`T: PartialEq`, `impl
  Display`) to its declaration in a copy of klc's `lib/prelude.kl`. On an
  operation that runs a type's own `impl` (the operator of `==`, `!=`,
  `<`, `<=`, `>`, `>=`; the name of `print`, `format`, `append` to a
  String, `f.write`, `f.write_debug`, `clone`, `drop`), go to definition
  and go to implementation open the function it runs (`eq`, `lt` or
  `partial_cmp`, `fmt`, `clone`, `drop`), or the `#[derive(PartialOrd)]`
  of a derived order; this is for a value whose own type has the `impl`
  (not a field of it), outside generic code. Find references on such a
  function (an `impl`'s `eq` or `fmt`) lists those operations too.
- **Completion** offers the names in scope (locals, functions, types,
  devices), the built-in functions, types (`Option`, `Result` too), the
  variants `Some`, `None`, `Ok`, `Err`, and keywords. After a `.` it
  offers what can follow: a struct's fields and the methods its value can
  call (through pointers too; another module's private ones left out), an
  `Option`'s or `Result`'s methods, `len` and `cap`, an enum's variants and functions (`Mode.`), a type's
  associated functions (`Point.`, `shapes.Rect.`), a device's registers (`Board.`),
  a register's fields (`Board.switches.`) and a module's `pub` items with
  their signatures and doc comments (`shapes.`), even while the line
  doesn't parse yet. After `use ` it offers the `.kl` files next to yours,
  the folders there and klc's libraries; after `use geo.`, what is in `geo`.
- **Generic traits** (chapters 11 and 12; extension 0.9.1): hover on an
  operator of a type of yours (`a + b`, `-a`, `b += c`, `g[i]`, and
  `g[i] = v`, which calls `index_mut`), on a `?` that converts the error
  and on `x.into()` names the function that runs (`V.add`, `F.from` of
  `impl From<E> for F`, the `from` of `impl From<i16> for V`), and go to
  definition opens it. On an associated type or constant (in its trait, an
  `impl`, a projection `T.Item`, a binding `Output = T`, `<u8 as
  Bounded>.MIN`, `T.MIN`) hover shows its declaration and doc comment, what
  it is there (`MIN: u8`) and the `impl` that gives it, and go to
  definition opens that `impl`'s `type`/`let` line (the trait's
  declaration where the type isn't known); rename and find references
  cover the trait's item, every `impl`'s and every use. Hover on an
  inherent constant (`Fixed.ONE`) says whose it is, on a trait's
  parameter shows its default (`Rhs = Self`), and bounds show their
  arguments and bindings (`T: ops.Add<Output = T>`). Completion after
  `Fixed.` offers its inherent constants, its traits' functions and
  constants (`from`, and with `use ops;` the operators' methods); after
  `T.` its bounds' associated types in a type and their constants and
  functions in an expression; after `<T as ` and in bounds the traits the
  file sees; after `where` the item's type parameters; inside an `impl` of
  a trait the missing `type` and `let` lines and methods, the trait's
  arguments written in (`fn mul(self: Self, rhs: i64) -> V`). Signature
  help on a trait's method fills in what it knows (`fn V2<T>.add(self:
  Self, o: V2<i64>) -> V2<i64>`). The outline lists a trait's and an
  `impl`'s associated types and constants, an inherent constant as
  `V.ZERO`, and an `impl` with its trait's arguments (`impl Conv<i16> for
  V`). Quick fixes write a missing method, type or constant, turn an
  `impl Into<W> for i16` into `impl From<i16> for W` (its `into` written
  as `from`), write `impl ops.AddAssign` (`<i64>` for `m += 5`) from the
  `ops.Add` of a `Copy` type that isn't generic, add a bound with its
  `use ops;`, and give each trait's
  qualified form for an ambiguous call (`<Sq as Zero>.zero()`).
- **Iteration** (chapter 12; extension 0.10.0): hover on a `for`'s `in`
  over an iterator shows the `next` it calls (`fn Fib.next(var self) ->
  Option<u64>`, the trait's for a type parameter; over a range or an array
  `in` is the loop's own), and go to definition opens it. Inside
  `Iterator<` in a bound completion offers `Item = `, and inside any
  trait's `<` the bindings of its associated types not written yet (after
  `Item = `, the types and every other name). Hover on `sum`,
  `enumerate`, ... shows `Iterator`'s method, and on `into_iter()` what it
  makes. A range completes `Iterator`'s methods after its own, and a
  `[dyn]T` or `box []T` that `into_iter()` can take (not through a view or
  as an element) completes `into_iter`; a sequence completes `iter` (and
  `iter_mut` where it is writable), a `str` or String `bytes`, an
  iterator `copied` and `cloned`, each with a hover (chapter 12's
  borrowing iterators) that shows what the call makes, `xs.iter() ->
  iter.Iter<i64>`, before the general form; go to definition opens the
  code in klc's lib/iter.kl that makes it. A type written with arguments
  shows them on hover (`T = i64` on `iter.Iter<i64>`), a library type as
  its file declares it (`struct Iter<'a, T>`, in klc's library `iter`),
  and a local holding an adapter over one of them the iterator it holds
  (`iter.Iter<str>`: the sequence can't change while it is used); a type a
  program can't write yet (`iter.Copied<iter.Iter<i64>, i64>`) is said so.
  The parameter of a `filter` closure over views of views (`|w|` over
  `ws.iter()` of strs) says it may only be read in place there (chapter
  12). In a `for` header,
  `for x in it.take(3).` completes and `it.take(` gets signature help. A
  `for` over an owned array by value (`for s in words` with Strings) has
  the quick fix `.into_iter()`.
- **Closures** (chapter 7; extension 0.11.0): hover on a closure's `|`
  shows its type and kind (`{closure@main.kl:23:15}: FnMut(i64)`), how it
  captures each variable (`total` by a writable view, `limit` by copy) and
  whether it is a view closure; on a local holding one the same; on a
  generic function whether it only calls each closure parameter (`F` is
  only called: it may be a closure that holds views). Signature help
  inside a call of a closure shows its parameters, go to definition from a
  closure local's use goes to the closure, and rename and references of a
  captured variable cover its uses in closure bodies. Quick fixes: `move`
  for a closure given to a function that keeps it and only reads the
  variables it views (never for one that writes one: `move` would make it
  write its own copy), a `let` copy of a small `var` it reads (`let
  limit = limit;`), `var f = f;` as the function body's first statement
  for a parameter called as `FnMut` (once for all its calls), `Fn(i64)`
  for `Fn<(i64,)>`, and a block for `|x| -> i64 x`.
- **Collecting, the vector and `rev`** (chapters 5 and 12; extension
  0.12.0): the extension highlights `FromIterator` and
  `DoubleEndedIterator`. After `.`, a `[dyn]T` or String completes `push`, `pop`,
  `insert`, `remove`, `swap_remove`, `truncate`, `clear`, `extend`,
  `extend_from_slice` and `reserve`, and an iterator completes `collect`,
  `partition` and `unzip`, and `rev` (with `next_back`, `nth_back`, `rfind`
  and `rfold`) only where it goes backwards: not after `enumerate()` or
  `step_by(k)`. Hover on `collect` says what builds the target: "built by
  klc's rule: `Option<[dyn]i64>` from `Option<i64>`s, stopping at the first
  `None`" for an `Option`, "built by klc's `impl FromIterator<T> for
  [dyn]T`" for a `[dyn]`, or the `impl` of your own type. Signature help
  works inside `v.insert(`, and go to definition on a vector's method
  opens its helper in lib/slice.kl, and on `collect` or `rev` the
  prelude's.
- **Trait objects** (chapter 11; extension 0.13.0): after `box dyn `,
  `*dyn ` and `*const dyn `, completion offers the traits that can be
  `dyn`; after `.` on a trait object its methods a trait object can call
  (a `box dyn Iterator`'s every `Iterator` method). Hover and go to
  definition on a call through one show the trait's method. Quick fixes:
  `box ` before a value where a `box dyn` is expected, `drop(b)` for
  `free(b)` of a `box dyn`.
- **Lifetimes** (appendix A; extension 0.15.0): the editor tells a
  lifetime (`*'a const T`, `str<'a>`, `'static`, `struct Lexer<'a>`) from
  a loop's label (`'outer: for`, `break 'outer`) and colours them apart;
  `'a'` stays a character. Hover on a function shows its signature with
  every lifetime written, the elided ones named as you would write them:
  `fn src(p: *const Lexer) -> str` shows as `fn src<'a, 'b>(p: *'a const
  Lexer<'b>) -> str<'_>`, with the line "lifetimes: `p`: 'a, what it holds
  'b; the result: what `p` holds, or `p` itself, as its body decides" (the
  `'_` is held elision: the body decides) and the list of the elided ones.
  Hover on a lifetime says what declares it (`fn longest<'a>`, `impl<'a>
  Lexer<'a>`, or `struct Lexer<'a>`, also from an `impl Lexer` that names
  it without declaring one) and what it outlives (`'b: 'a`); on `'static`
  what it means. Go to definition on a lifetime opens its declaration, and
  on a label its loop's label; find references lists the lifetime's
  places within what declares it (a function's `'a` is not another
  function's, nor a label `'a` in its body).
- **Setters** (appendix A, "Setters" and "Pointers to views"): hover on a
  function that stores a view through its writable parameter says it has a
  store effect, and `klc doc` gives it a "Stores" line; hover on a view of
  a value that holds views (`let q = &s` of a `str`) says so; an error
  about a view a setter stored notes where it went ("the view of `b[..]`
  went into `s` here").
- **Modules**: the server reads a module from its open editor if it has one
  (unsaved changes included), else from the disk. A problem in a module
  shows in the module's editor when it is open, else on the `use` line that
  brings it in, with a link to the place. A file without `fn main` is
  checked as a module: with the program that uses it, when that is open
  too (so the devices of the program's `use board;` are there).
- **The outline** (and Go to Symbol, Ctrl+Shift+O) lists the functions,
  methods (as `Point.len`), structs and their fields, enums and their
  variants, devices with their
  registers, top-level variables and handlers. A generic function's or
  type's entry shows its type parameters and bounds
  (`fn<T: Copy, E: Debug>(r: Result<T, E>) -> ...`).
- **Go to Symbol in Workspace** (Ctrl+T) lists the declarations of the
  program's modules, as the outline does, whose name contains what you
  type (in any case): functions, methods, structs, enums and variables, a
  generic one once (never one of its instances). klc's own libraries
  aren't listed.

The server rechecks the whole program on every change; for a thousand lines
that takes a few milliseconds.

## Renaming, signature help and quick fixes

**Rename** (F2, or right-click > Rename Symbol) renames what the name under
the cursor refers to, everywhere the program uses it: a local or parameter,
a function or method, a struct, enum, field or variant, a top-level
variable or constant, a module, a device, register or register field of your own, a loop's label (`'outer`, with or without the quote),
a lifetime (`'a`, likewise).
It knows what each name means, as go to definition does, so another
variable that happens to have the same name is left alone, and so are
strings and comments. A module's item is renamed in the module's file, in
every file that uses it (`shapes.area`, and the `use shapes.{area}` list),
and in every program and module that uses it, next to the module or in
another folder of the project, directly or through other modules, whether
their files are open or not (klc reads an open one from its editor); VS Code leaves the files it changed
unsaved, to look at before saving (Undo puts them back), and applies
nothing if one of the open files changed while klc worked. Renaming a
type keeps `Self`, which still means it. F2 works on a name in a `use
shapes.{area}` list too. A lifetime is renamed where it is declared and
used: a function's in the function, an `impl`'s in its header and
methods, a struct's or enum's in its declaration and in each `impl` of it
that names it without declaring its own (`impl Lexer` with `-> str<'a>`);
a label of the same name is left alone. `'static` and `'_` can't be
renamed, nor can a lifetime that isn't declared, and the new name can't be
`'static`, `'_`, or a lifetime already declared or written where the
renamed one is (`'b` for `'a` in `fn f<'a, 'b>`).

**A module** is named after its file, so F2 on its name (in `use
geo.shapes;` or before the dot in `shapes.area`) renames the file too:
`geo/shapes.kl` becomes `geo/forms.kl`, and every `use`, `part of` line and
`shapes.` in every program of the project changes with it. Comments aren't
changed, nor the examples in `///` comments: a message says when one of the
module's own names it, since `klc test --doc` then fails. A part's name in
`part shapes_area;` works the same way. The name after `as` belongs to the
one file that says it, so renaming that changes no other file. The new
name mustn't be a file that is there already, one of klc's libraries, or a
name that a file using the module has for something else, a local variable
included. In VS Code you can also rename the file in the explorer: klc
changes the `use`s, and if it can't, the file is renamed all the same and a
message says why the `use`s weren't. Only a new name in the same folder is
followed: after moving a file to another folder, or renaming a folder, put
the `use`s right yourself. An editor that can't rename files for a language
server gets a message instead.

When a rename can't be done safely, nothing changes and the message says
why. Some names can't be renamed at all: Kl's built-ins (`print`, `Some`),
what klc's libraries declare (`text.parse_int`, `Board.leds`; their files
aren't yours to change) and the libraries themselves, `self` and `Self`, `main`, the name of a
device's interrupt, and an `extern fn` or `export fn`, whose name is the C
symbol (rename it in the C code and the declaration by hand). The new name
must be a name, not a keyword or a built-in one (`while`, `String`), and
it mustn't clash: another item of the module, field or method of the
same type, variant of the same enum, or a label of a loop around or inside
it; or a variable or item already visible where the name is written, which
would hide it or be hidden. A program with a syntax error can't be renamed
until it parses, since what doesn't parse can't be searched; nor can a
name that also appears in code klc skipped because of another error
(a function defined twice, an `impl` of a misspelled type): the message
says where, and which error to fix first. Neither can a module's item
when a file next to it or using it mentions it but doesn't parse, or when the folders using it have
more than 400 `.kl` files, or the project 10,000 (folders named `.x` aren't searched). As a
last check, klc checks the program with the change made: it must have no
new error, and every other name, an unknown one too, must still mean what
it meant.

**Signature help** appears when you type `(` or `,` in a call: the
function's signature with the parameter you are at in bold and its `///`
doc comment, also while the line doesn't parse yet. For a method called on
a value (`p.shift(`) the receiver isn't a parameter; called as
`Point.shift(&p, ...)` it is the first. It works for functions, methods,
associated functions, `extern fn`s, function values (`f: fn(i64) -> i64`),
enum variants that hold values (`Shape.Circle(`) and the built-ins:
`alloc` has two forms, `assert` with and without a message, and `print`,
`format` and `os.eprint` take any values, shown as `values...`.

**Quick fixes**: where a problem has a mechanical fix, a light bulb offers
it (Ctrl+. on the problem), and the fix is a precise edit:

| Problem | Fix |
|---|---|
| calling an `extern fn` or `unsafe fn` outside `unsafe` | wrap the call in `unsafe { }` (in parentheses when `.x`, `[i]` or `?` follows: `(unsafe { mk() }).show()`) |
| changing a `let` local (`x = 2`, `append(&xs, ...)`) | declare it with `var` |
| `Option.Some(x)`, `Result.Ok(v)`, as a value or a pattern | `Some(x)`, `Ok(v)` |
| a variable a handler and `main` share isn't `shared` | `shared var` (when its type can be shared) |
| `shared let` (it never changes) | remove `shared` |
| an `unsafe` block that needs none, `unsafe extern fn`, `export fn main` | remove the word |
| a misspelled name, type, field, method, variant or module item ("did you mean `count`?") | the name it means |
| `text.parse_int` without `use text;` (a library, or a `.kl` file next to yours; not when `text` names something of the file) | add `use text;` |
| a module's item used without its module (`area` for `shapes.area`) | write `shapes.area` |
| another module's item that isn't `pub` | add `pub` in that module's file (not when it shows a type of its module that isn't `pub`) |
| `` `buf` is dropped here, freeing the memory a raw pointer was made from `` (chapter 6) | ``insert `forget(buf);` `` (the memory must stay alive: something keeps the pointer) or ``insert `drop(buf);` `` (nothing does), before the closing brace, the `return`, `break` or `continue`; offered only where `buf` surely holds a value there, no `defer` reads it, its name is the variable's and the program still compiles with it: not at the end of a block that gives a value (an `if` or `match` as a function's last expression), not before a `return` or `break` whose value reads `buf` (or a view), nor before an assignment |
| `free` of a `box T` in generic code, which frees the box and not the `T` in it (chapter 10) | ``use `drop` ``, or add the bound `T: Copy` |
| a function returning a view with two view parameters it could view ("callers couldn't tell which one the result views", chapter 6) | name the lifetime the result lives for: `fn bigger<'a>(a: *'a const i64, b: *'a const i64) -> *'a const i64` (`'a` declared, and written at every view position of those parameters and of the result) |
| `collect` (or `partition`) of strs into a `[dyn]str` ("would put views in `[dyn]str`", chapter 12) | collect `String`s: `.map(\|s\| format(s))` before `.collect()`, and `[dyn]String` for the written `[dyn]str`; offered only for a `collect` whose target is written (`let ws: [dyn]str =`, `collect.<[dyn]str>()`) or a `partition`, and only when the program has no new error with it (not when the vector is later given strs or passed as a `[dyn]str`) |
| a field read through a view of a view (`\|w\| w.len` in a `filter` over `ws.iter()`: "type *const str has no field `len`") | read through both views: `(*w).len` (a struct's field and a tuple's `.0` too), when the program then has no new error |
| a setter storing a parameter whose view lifetime isn't written ("can't store `t` in `self.f`", appendix A) | name `t`'s lifetime: `t: str<'a>`, one offer per lifetime in scope, each only when the program then has no new error |

"Did you mean" suggests only what fits there: a value where a value is
needed (not a module or `print`), a constant in a constant's value, a module
or type before a `.`, a method the calling module may call; of two equally
close names, a swap of two letters first (`i46`: `i64`). Names of one or two
letters get a suggestion only for a difference of case.

Each fix only gets past its own problem: making `x` a `var` can't decide
whether changing it was right. Fixes are offered on a module's file too,
and never change klc's libraries.

Generic code (chapter 10): hover on a generic function or
type shows its type parameters and bounds, on a call the type arguments it
gives (`T = i64`), on a type parameter its bounds and item; completion
offers the bounds after `T:` or `+` in a declaration's list, the type
parameters as types (also while a signature is being typed), after
`Stack.<i64>.` the type's items, and after `s.` on an instance the
methods whose `impl`'s bounds it meets; signature help works after
`f.<T>(`; a method's hover names its bounded `impl`; F2
renames a type parameter within its item; the light bulb adds a missing
bound where the parameter is declared (`T` to `T: PartialEq`) and turns
Rust's `f::<T>(...)` into `f.<T>(...)`.

Traits (chapter 11): hover on a trait (or a prelude trait's name, as a
bound) shows its declaration, with its supertraits and each method's
signature (a provided one with `{ ... }`), and its doc comment; on a
call of a trait's method its signature, its trait, and what answers the
call there: "answered here by `impl Shape for Square`", "by the trait's
provided body", "derived", "built into Kl for `i64`", or in generic code
"the implementation of each type `T` is made for"; on a trait method's
declaration whether it is required or provided; on `Self` in a trait,
`Self: Shape`; on an operation that runs a type's own `impl` (`==`, `<`,
`print`, `drop`, ... as above) the function it runs. A program's trait
in a bound is shown by name (`fn total<T: Named>`), and klc's `cmp` as
`cmp.Ordering`. Completion after `x.` lists, after the type's own
methods and fields, the methods of the traits it has: the program's it
implements and the prelude's (`eq` and `ne` on a struct, `max` and
`cmp` on an `i64`, `clone`; not `drop`, and `fmt` only where the type
writes it); on a bounded `T` its bounds' methods, supertraits' included;
after `f.` on a `*Formatter`, `write` and `write_debug`. After `Shape.`,
`m.Shape.`, `T.` (a type parameter: its bounds') or `Self.` in a trait
it lists the trait's methods and associated functions; after a type
(`Square.`), its own associated functions and its traits' functions.
Trait names are offered after `T:` or `+` in a declaration's type
parameters, after `trait Named: `, and after `impl ` (with the program's
types, for an `impl` of a type's own); in `#[derive(` the derivable ones
(`PartialOrd`, `Ord`, `Copy`, `Clone`, `PartialEq`, `Eq`, `Debug`); after
`#[`, `allow(all_zero_drop)`, and in `#[allow(`, `all_zero_drop`. On an
empty line inside `impl Shape for X {` (or after `fn ` there) it offers
the trait's methods the `impl` doesn't write, each inserted whole with
the body `panic("not implemented")`. At a statement it offers the
program's traits (for `Shape.area(&s)`) and `drop`. Signature help on a
trait's method called on a value (`s.scale(1, 2)`) leaves the receiver
out, as for any method. The outline lists each trait with its methods
(its supertraits in the detail) and each `impl Shape for Square` with
its methods; Go to Symbol in Workspace lists the program's traits too.
Quick fixes implement the missing methods (each type written as the
`impl`'s file names it, `use cmp;` added when the signatures need
`cmp.Ordering`; bodies `panic("not implemented")`), add a bound, a
`use` for a trait the file doesn't see, or `#[derive(PartialOrd)]` for a
type compared with `<`, turn `x.drop()` into `drop(x)`, and remove a
`pub` in an `impl`. F2 on a trait renames it everywhere it is named
(bounds, `impl` headers, supertraits, `Shape.area(...)` calls, `use
m.{Shape}`); on a trait's method (in the trait, in an `impl`, or at a
call) it renames the method in the trait, every `impl` and every call,
and is refused when another method of the trait has the new name, when
an implementing type has a function, field or variant of that name or
another trait's method of it (`eq`: the prelude's `PartialEq`), and for
the prelude's methods themselves.

## Formatting

Kl has one layout, and `klc fmt` puts code in it, the way `gofmt` does for
Go. **Format Document** (Shift+Alt+F) formats the file, **Format
Selection** the lines you selected, and with format on save each save
formats the file first:

```json
"[kl]": { "editor.formatOnSave": true }
```

(in your settings.json; or tick "Format On Save" in the settings). It
fixes the layout and nothing else:

- **indentation**: 4 spaces per block level; a line inside brackets that
  are still open is one level in from the line that opened them, and a
  statement's later lines (`let x = a +` and then `b;`) one level in from
  its first;
- **spaces**: around binary operators, `=`, `->` and `=>`, after commas,
  colons and semicolons, inside braces (`Point { x: 1 }`, `{ return a }`,
  but `{}` and `use m.{a, b}`); none after a prefix `-`, `!`, `&` or `*`,
  inside `()` and `[]`, around `.`, `..` and `..=`, before `?`, or in types
  (`*const u8`, `[]i64`, `Option<i64>`); a lifetime is tight after its
  quote and after `*`, `[]` or `<`, with one space after it in a view
  (`*'a const u8`, `[]'b i64`, `str<'a>`, `<'a, 'b: 'a, T: 'a>`, `dyn Tr +
  'static`);
- **blank lines**: at most one in a row, none at the start or the end of a
  block or of the file;
- **braces**: a `{` alone at the start of a line moves to the end of the
  line before (`fn main()` then `{` becomes `fn main() {`);
- white space at the end of a line goes, Windows line ends (CR LF) become
  LF, and the file ends with one newline.

It keeps your line breaks (it never joins or splits lines, so a short
`if a > b { return a }` stays on one line, and a long line stays long),
every comment where it is, and the text inside strings and comments
exactly. A comment at the end of a line keeps one space before it, or, if
you lined it up with others (two spaces or more), its column; a register
list in a `device` keeps its columns the same way:

```kl fragment
device Sensor at 0xF009_0000 {
    reg data   : R u8 @ 0x00 consuming;   // a byte from the FIFO
    reg status : R u2 @ 0x08 { empty: bit 0, full: bit 1 }
}
```

Formatting never changes what a program means: klc fmt checks that the
result has exactly the same tokens and comments, in the same order, and
writes nothing otherwise. A file with a syntax error isn't formatted at all
(the error list says why), so a save with a half-typed line leaves the file
as it is. Two things can still change: where a panic says it is (`panic
at main.kl:4:13`): its column when spaces change before it on its line,
and its line when blank lines go or a `{` joins the line before; and the
text a failed `assert(c)` prints, which is the condition as written (only
a line break and the next line's indentation become one space, so spaces
the formatter adds or removes inside it show).

A lone CR (old Mac line endings, no LF) is an error, for klc as for the
formatter: convert to LF or CR LF first. Files with CR LF become LF on disk,
a CR LF document in the editor keeps CR LF, and a byte order mark is kept.

A `#[derive(...)]` goes on the line before its item: `#[derive(PartialOrd)]
struct P { ... }` on one line becomes two (a comment after the attribute
stays on its line). Other attributes (`#[repr(C)]`) stay where they are.

From the command line:

```sh
klc fmt main.kl shapes.kl     # rewrite these files in place
klc fmt .                     # every .kl file below this directory
klc fmt --check src           # change nothing: list the files that would change
klc fmt --diff main.kl        # change nothing: show the changes as a diff
klc fmt --stdin < a.kl > b.kl # standard input to standard output
```

`--check` and `--diff` exit with 1 when something would change, so a
script or a commit hook can insist on formatted code. A directory's hidden
directories, cache directories (Cargo's `target/`) and symbolic links are
skipped. A file is rewritten through a new file renamed over it, so an
interrupted run never leaves half a file; through a symbolic link named
on the command line, the file it points to is rewritten and the link
stays. A file with other hard links (a new file would part them; give it
one name, or use `--stdin`), a read-only file and one you can't write are
not written: klc fmt says so and exits with 1, as it does for a missing
path or a directory it can't read, after doing the rest.

## Building and running

The commands (Command Palette, "Kl: ...") work on the active file, which
they save first. They run as tasks in the terminal panel, and errors from
the build land in the Problems view with a link to the line.

| Command | x86_64-linux, arm64-macos | klausscpu-none | klausscpu-linux |
|---|---|---|---|
| Kl: Build | `klc build` | `.elf` for the emulator or the board | the board's Linux |
| Kl: Run | `klc run` (on this machine, whichever of the two is set) | build, then `klausscc --emulate` | as Run on board |
| Kl: Run (checked) | as Run, with `--checked` | | |
| Kl: Run on board | | | build, `scp` to the board, run it over `ssh` |
| Kl: Run tests | `klc test` | `klc test --target klausscpu-none` (on the emulator) | `klc test` on the PC or Mac (the board's klc runs them there) |

A run's terminal is the program's: `kl.runArgs` are its arguments, and
what you type there is its standard input (`os.read_line`, chapter 14),
on the board too (`ssh -t` gives it a terminal); the terminal takes the
focus when the run starts. The programs go to `.kl-build/<target>/` next
to the source (add `.kl-build/` to your `.gitignore`). The same tasks can go in `tasks.json`
with `"type": "kl"`; editors/vscode/README.md shows how.

### Tests

"Kl: Run tests" runs the active file's tests (chapter 15) with `klc test`.
Each failing test's line, `FAIL  NAME (FILE:LINE:COL: message)`, also goes
to the Problems view, at the panic's line (an `assert_eq`, an `unwrap`) or,
when nothing panicked, at the test. Above each `test fn` a **Run test**
link (a code lens) runs that test alone (`klc test FILE --filter NAME
--exact`).

## Debugging

### Debug information

`klc build -g` (any target) puts DWARF in the program: every instruction's
line and column, a lexical block for each block, `match` arm and `for`
loop (so a name declared twice shows the right variable), the locals,
parameters and top-level variables, and the types (an `f64` is C's
`double`, which kl_lldb.py shows as Kl prints it inside a value: `2.0`,
`1e300`). With `-g` klc compiles at
`-O0` unless you give another level; at `-O2` stepping jumps around and some
variables show as "not available", as in C.

```kl
struct Point { x: i32, y: i32 }

enum Shape { Circle(i64), Rect(i32, i32) }

fn area(s: Shape) -> i64 {
    match s {
        Shape.Circle(r) => 3 * r * r,
        Shape.Rect(w, h) => (w * h) as i64,
    }
}

fn main() {
    let p = Point { x: 3, y: -4 };
    let shape = Shape.Rect(6, 7);
    var name: String = [];
    defer free(name);
    append(&name, "point ", p.x);
    let nums = [10, 20, 30];
    let view = nums[1..];
    print(name, " has area ", area(shape), ", ", view.len, "\n");
}
```
```text output
point 3 has area 42, 2
```

Stopped on the `print` line, lldb's `frame variable` shows (the Variables
view shows the same, as a tree):

```text
(Point) p = {
  x = 3
  y = -4
}
(Shape) shape = Rect(6, 7) {
  _0 = 6
  _1 = 7
}
(String) name = "point 3"
(i64[3]) nums = ([0] = 10, [1] = 20, [2] = 30)
([]const i64) view = len=2 {
  [0] = 20
  [1] = 30
}
```

A debugger reads Kl's types as C ones (DWARF has no Kl): integers and
pointers keep their Kl names (`i64`, `*Point`, `box Node`); `str` and slices
are structs `{ ptr, len }` and `[dyn]T` and String `{ ptr, len, cap }`; a C-like
enum shows its variant's name; a tagged union is `{ tag, payload }`, with a
member of the payload union for each variant. The extension loads lldb
formatters (`editors/vscode/lldb/kl_lldb.py`) that show `str` and String as
text, slices and `[dyn]` arrays with their elements, a tagged union as its
active variant (so `Option` and `Result` values show as `Some(3)`,
`None`, `Ok(42)`, `Err(Bad)`, under their types' names, `Option<i64>`), a
tuple as `(3, "a")` (its type named as written, `(i64, str)`; its elements
are `_0`, `_1`..., so `frame variable t._1` reads one), and `u8` as a
number. In the Debug Console you can type lldb
commands (`frame variable`, `memory read`, `watchpoint set variable x`);
expressions use C syntax (`p p.x + 1`), and calling functions from them
doesn't work on KlaussCPU.

A method is named as it is written after its type: `Point.len` in a
backtrace (`shapes.Rect.area` for a module's type), and `b Point.len` or
`breakpoint set --name Point.len` stops in it. As for any function, a
breakpoint by name stops at the body's first line, after the parameters
are stored (as clang's code does), so `frame variable *self` there shows
`self`, and the backtrace the parameters' values; stepping into a call
stops there too. A method nothing calls isn't in the
program, so there is nothing to stop in. One clash of names is possible:
the program's `Counter.bump` (a method) and a function `bump` of a module
named `Counter` (used by another module) are both `Counter.bump` to the
debugger; their symbols differ, so the program is right, but a breakpoint
by that name stops in both. Rename one, or break by file and line. The
same holds for a program's own trait named like the prelude's
(`Iterator`) implemented for the same type as the prelude's in another
module: both functions are `Iterator<counter.Counter>.next` to the
debugger, so `b Iterator<counter.Counter>.next` stops in both. And for a
program's own `iter.kl` beside klc's library of that name: its types and
lib/iter.kl's are both shown as `iter.Enumerate<...>` and so on. (Their
symbols and LLVM types are kept apart, so the program is right.)

An instance of generic code is named with its type arguments, without
spaces: `max<i64>`, `Stack<i64>.push`, `coll.Stack<geo.Point>.push` in a
backtrace, and `b max<i64>` stops in that instance (lldb takes the name as
written). The function names are in a symbol's form: no space after a
comma (`Pair<i64,bool>.swap_ab`, `id<(i64,i64)>`), `->` without spaces
(`id<fn(i64)->i64>`), and a colon where a type has a word before it
(`id<box:i64>` for `box i64`, `id<*raw:u8>`, `id<*const:u8>`). lldb shows
the types of values with spaces, `(Pair<i64, bool>) p`, so a name copied
from `frame variable` into `b` finds nothing: write the symbol's form,
`b Pair<i64,bool>.swap_ab`. A breakpoint on a line of a generic body has
a location in each instance that has code on that line (a function that
only returns an aggregate may have none there: the copy is attributed to
the closing `}`), and stops in all of them. An instance's type shows as
written, `(Stack<i64>) s = { items = len=1 ... }`, a generic enum's value
as its variant, `Node(...)`.

A trait's method for a type is named `Trait<Type>.method`: `b
Shape<Square>.area` stops in `Square`'s `area` (also when it is reached
through `total<Square>`), `b Shape<geo.Point>.area` in a module's type's,
and a provided method has one for each type that uses it
(`Shape<Square>.describe`). A breakpoint on a line of a provided body
stops in each of those instances that has code there. klc's own drop and
comparison functions are named for their type, `drop<Holder>` (what
`drop(x)` runs for a `Holder`) and `cmp<Version>` (a derived or built-in
order), with no source line: `bt` from a `Drop`'s `drop` or a field's
`partial_cmp` shows them, and `b drop<Holder>` stops in one. An automatic
drop has no line of its own: it is attributed to the closing brace of its
block (or to the `return`, `break` or `continue` that leaves it). So `next`
at the end of a block stops on its closing brace when something is dropped
there. kl_lldb.py tells lldb to avoid stepping into klc's `drop<T>`
helpers, so `step` on that line goes through them: it stops in the `Drop`
of each local whose own type has one (`let t = Tok { ... };`: `Drop<Tok>.drop`),
but a `Drop` that runs for a part of a local (a field, a payload, an
element, what a box holds) may be stepped over, and whether it is depends
on the helper's code and differs between the PC and bare metal. To stop in
a `Drop` every time, set a breakpoint on it (`b Drop<Tok>.drop`); `bt`
there shows it called from the helpers at the brace. A block that drops nothing has no stop on its closing brace. The same rules of
names as for generics apply (no spaces, `Pair<i64,bool>`), and `frame
variable` in a `fmt` shows `self` and the values as elsewhere; a
`Formatter` has nothing to show.

An iterator's methods are named as any trait's: `step` on the line of a
`for` over an iterator stops in the `next` it calls, `Iterator<Fib>.next`
(`bt` shows the loop's function below it), and a provided method has an
instance per iterator type, `Iterator<Fib>.count`, `Iterator<Range<i64>>.count`,
`Iterator<iter.Enumerate<Fib>>.count`: `breakpoint set --func-regex
"^Iterator<.*>\.count$"` stops in each. An adapter is a struct of
lib/iter.kl's, shown with its fields (`(iter.Enumerate<Fib>) e = { iter =
(a = 0, b = 1, limit = 9) n = 0 }`). A `rev()` is an
`iter.Rev<..>` holding the iterator it turns round, and a `[dyn]` that a
`pop` or `truncate` shortened shows the elements it has left, as it does
after any other change.

A generic trait's method is named with the trait's arguments after the
type, `Trait<Self,Args>.method`, written with no spaces, and with the
trait's module in front when the trait is a library's (`ops.`): `b
ops.Add<V2<i64>,V2<i64>>.add` stops in the `add` of
`impl<T: ops.Add<Output = T>> ops.Add for V2<T>` made for `V2<i64>` (an
operator `v + w` calls it, and appears in a backtrace under that name),
`b Scale<geo.Pt,i64>.scale` in the `impl Scale<i64> for geo.Pt`, and `b
From<fixed.Fixed,i16>.from` in `fixed.Fixed.from(3)` (a trait of the
program's main file, or of the prelude like `From`, has no module in
front; one of the program's module `geo` would be `geo.Scale<...>`). A
defaulted argument is written out (`ops.Add<fixed.Fixed,fixed.Fixed>.add`),
and each `impl` of one trait for one type
has its own symbol, so `Scale<geo.Pt,i64>.scale` and
`Scale<geo.Pt,unit.Unit>.scale` don't clash. Operations klc makes itself, an
`i64`'s `+` or a built-in conversion, are instructions in the caller and
have no function to stop in.

A closure's body is a function named after the function it is in,
`main.{closure#0}` (numbered in source order; a nested one
`main.{closure#1}.{closure#0}`, a generic function's
`largest<i64>.{closure#0}`): `b main.{closure#0}` stops in it, and a
closure given to a function that only calls it stops at each call, with
the caller below it in `bt`. In the body, `frame variable` shows the
captures by their names (`total`, `limit`), a viewed one through its
view, so a write shows in the caller's frame too; the receiver `self` is
the closure, which kl_lldb.py shows as `{closure@main.kl:18:15} total=&0
limit=3` (a view as `&` and what it views).

A trait object (`box dyn Shape`, `*dyn Shape`, chapter 11) shows the
value behind it: `frame variable b` gives `(box dyn Shape) b = Sq { side:
3 }`, with `side` as a child, `null` for a null one. kl_lldb.py finds the
concrete type through the debug information of the object's vtable (each
vtable is a variable whose type ends in a member of the concrete type), so
it works for any type: a module's, an adapter chain's, a function
value's; without kl_lldb.py (or `-g`) the object shows its two words,
`pointer` and `vtable`. A breakpoint in a method reached through a trait
object stops there with the caller below it in `bt`.

Kl's `main` is the debug information's `main`; the C `main` that calls it
(klc's start-up) is there too, marked artificial, so a breakpoint on the
function `main` stops twice. Use line breakpoints.

### Starting a session

Set breakpoints in the margin of the `.kl` file, then run **Kl: Debug**: it
debugs the active file on the current target. Or create a `launch.json`
(Run and Debug > "create a launch.json file" > "Kl (lldb-dap)"), which
offers a configuration for each target:

```json
{
  "type": "kl",
  "request": "launch",
  "name": "Kl: debug bare metal on the emulator",
  "program": "${file}",
  "target": "klausscpu-none"
}
```

`program` is the `.kl` file; `target` defaults to `kl.target`; `args`,
`stopOnEntry`, `checked` (a checked build) and `port` are optional, and other
lldb-dap attributes (`initCommands`...) pass through. Every session first
builds the program with `klc build -g`; if that fails, the errors are in the
Problems view and no session starts. Then:

**This PC** (`x86_64-linux`) or **this Mac** (`arm64-macos`). lldb-dap starts the
program. Everything works on the PC: breakpoints, stepping in, over and out, the call
stack, locals and globals, watchpoints, and the program's output in the terminal. A
configuration with the other machine's target debugs on this one. On a Mac this hasn't been
tried from VS Code yet.

**Bare metal on the emulator** (`klausscpu-none`). The extension starts
`klausscc --input prog.elf --gdbserver PORT` and attaches lldb-dap to it.
The program's UART output is in the "Kl: emulator" terminal, and typing
there feeds the UART. Breakpoints (unlimited), stepping, the call stack,
locals and two hardware-style watchpoints work. Single steps never enter an interrupt handler (a pending interrupt is
taken on the next continue). The emulator stops when the session ends.

Reading device registers (`0xF000_0000` up) through the debugger is **off
by default** in klausscc, because some reads have side effects: reading a
UART's data register takes a byte from its FIFO, and a `consuming` register
changes when it is read, so merely showing a variable view or a memory
window could change what the program sees. `memory read` of a register
address then fails, and the values to look at are those in your variables.
To allow it anyway, turn it on in lldb:

```text
(lldb) process plugin packet monitor mmio on
```

In VS Code type the same in the Debug Console (it takes lldb commands; with
some lldb-dap versions prefix it with `-exec`, or `` ` ``). klausscc answers
"MMIO access enabled: device reads have side effects (e.g. UART RX pops)";
`process plugin packet monitor mmio off` turns it off again, and `... monitor
mmio` says which it is. Over JTAG on the board the same commands apply
(klausscc serves both).

**The board's Linux** (`klausscpu-linux`). The extension copies the program
to the board with `scp`, starts `lldb-server gdbserver 0.0.0.0:PORT prog`
there over `ssh`, and attaches to `board:PORT`. The program's output comes
through lldb, in the Debug Console. You need lldb-server on the board (see
klausscpu-llvm's `llvm/lib/Target/KlaussCPU/LLDB_SERVER.md`) and a kernel
with ptrace single step; breakpoints, stepping and two hardware watchpoints
then work as on the emulator. Programs that use registers must run as root:
the default `kl.board.host` is `root@`. This path has not yet been tried from
VS Code; the same commands work from lldb (below).

**Bare metal on the board, over JTAG** (`"target": "klausscpu-none",
"board": true`). klausscc loads the program over the UART, halts it at its
entry and serves core 1 over the board's USB-JTAG. The board's flash image
has the debugger built in (since 2026-11-24), so no special bitstream is
needed. Linux has the UART while it runs, so first reload the flash image
(`openFPGALoader -b nexys_a7_100 -r`), which leaves the board in its boot
loader. Afterwards, boot Linux again (klausscpu-runtime's
`tools/validate/board-check.sh --boot`). It also needs a klausscc built
with `--features board` and Vivado's hardware manager closed
(klausscpu-runtime's DEBUGGING.md, "The board"). Breakpoints, stepping,
variables and watchpoints behave exactly as on the emulator: watchpoints
stop right after the access. The program's output goes to the console UART.
Checked on the board from VS Code and from lldb on 2026-11-24: a
breakpoint, the variables, step over and a watchpoint (Variables: right-click,
"Break on Value Change").

### Without VS Code

The same sessions from the lldb command line, with klausscpu-llvm's lldb:

```sh
# This PC (on a Mac: --target arm64-macos, and `xcrun lldb`)
klc build -g prog.kl --target x86_64-linux
lldb prog -o 'command script import editors/vscode/lldb/kl_lldb.py' -o 'b prog.kl:12' -o run

# Bare metal on the emulator
klc build -g prog.kl --target klausscpu-none -o prog.elf
klausscc --input prog.elf --gdbserver 1234 &     # prints "waiting for a debugger"
lldb prog.elf -o 'gdb-remote 1234' -o 'b prog.kl:12' -o continue

# The board's Linux
klc build -g prog.kl -o prog && scp prog root@192.168.68.59:/tmp/
ssh root@192.168.68.59 lldb-server gdbserver 0.0.0.0:1234 /tmp/prog &
lldb prog -o 'platform select remote-linux' -o 'gdb-remote 192.168.68.59:1234' -o 'b prog.kl:12' -o continue
```

## On a Mac

There are two ways to work from a Mac, and both can be used on one Mac.

**VS Code on the Mac, the files on the PC** (Remote-SSH). The extension, klc, the programs
and the debugger all run on the PC, and "this machine" means the PC: everything in this
chapter holds as on the PC. Install the extension on the PC's side: run
`editors/install-vscode.sh` in the remote window's terminal, in the PC's checkout.

**Everything on the Mac** (macOS 14 or later, Apple silicon). In a checkout on the Mac, in
Terminal:

```sh
xcode-select --install             # Apple's command-line tools, if you have neither them nor Xcode
bootstrap/build.sh                 # klc, at build/klc
editors/install-vscode.sh          # finds VS Code in /Applications if `code` isn't on PATH
```

Then reload the VS Code window, and for debugging install the **LLDB DAP** extension.

- With `kl.target` at `auto` (the default) the editor checks for the Mac, and Kl: Run, Kl: Run
  tests and Kl: Debug use it.
- **Kl: Build** makes a program for the board's Linux, as plain `klc build` does on every
  machine. Without a KlaussCPU clang (the klausscpu-runtime and klausscpu-llvm checkouts beside
  kl's) it says so. To build for the Mac, choose `arm64-macos` in the status bar.
- **Debugging** uses the lldb-dap of the chosen Xcode or command-line tools (`xcrun -f lldb-dap`
  prints it; Xcode 16 or later has one). The first session makes macOS ask for permission to
  debug: that is the system's question, once. `klc build -g` leaves the debug information in
  `PROGRAM.dSYM`, beside the program in `.kl-build/arm64-macos/`, where lldb finds it.
- If klc isn't found, the message says where it was looked for. `kl.klcPath` names
  another one.

VS Code gives the Mac's user settings to a remote window too. A path that is right on one machine only
(`kl.klcPath`, `kl.lldbDapPath`) belongs in the settings' **Remote** tab for the PC, or in the
folder's own settings. So does `kl.target`: with `arm64-macos` chosen on the Mac, Kl: Build
on the PC is refused.

## Vim and other editors

Vim keeps syntax highlighting only (`editors/vim`; a label after `break`
or `continue` or before `: loop` is highlighted as a label, any other
`'a` as a lifetime). Any editor with an LSP
client can use `klc lsp` (stdin and stdout; the target goes in the
initialization options as `{"target": "klausscpu-linux"}`), formatting,
rename, signature help and quick fixes included: `editors/vim/README.md` has a configuration for Neovim's built-in
client and for vim-lsp, untested. Without one, `:w | !klc fmt %` and then
`:e` formats the file in Vim. (Don't filter the buffer through `klc fmt
--stdin` with `:%!`: on a syntax error it writes nothing to standard output,
and Vim would replace the buffer with that.) Debugging needs no editor: the
lldb commands above work in any terminal.

## Lints

`klc lint` checks a program as `klc check` does, then looks for code that
compiles but is probably a mistake, or that says in a roundabout way what
Kl says directly. It never changes what `klc build` makes: the lints run
only in `klc lint` and in the editor (below). Each warning is in klc's
usual format, and its last line names the lint and its group:

```text
$ klc lint sum.kl
sum.kl:3:9: warning: `i` is never read
3 |     for i in 0..3 {
  |         ^
  = help: name it `_i` to keep it
  = note: lint `unused_variable` (unused)
```

```text
klc lint [-A NAME|GROUP]... [-W NAME|GROUP]... [-D NAME|GROUP|warnings]... [--fix]
         [--config FILE] [--target T] [--mmio linux|mock] (FILE.kl... | --lib)
klc lint --list            the lints: name, group, default level, one line each
klc lint --explain NAME    what a lint flags and why, with an example
klc lint --names           every name klc accepts in an attribute
```

Each FILE.kl is a program, linted with its own modules; a module two
programs share is reported once. `--lib`, which takes no FILE or `--fix`,
lints klc's libraries instead, each as a program's one library (at
klausscpu-none, not the Linux ones). A program that doesn't compile gets its
errors and no lints. The exit status is 0 when the programs compile and no
lint is at `deny`, 1 when one doesn't or one is, 2 for a usage error.

**Levels and groups.** Each lint is at `allow` (not reported), `warn` or
`deny` (an error, counted in `N errors found`). The lints come in five
groups, `correctness` (probably a bug), `unused`, `clarity` (says less
than it seems to), `perf` and `style`, and `all` names every lint; a group
works wherever a name does. Each step below overrides the one before:

1. the lint's default (the table below);
2. the nearest `.kllint` file (below; none with `--lib`), or `--config FILE`;
3. `-A`, `-W` and `-D` on the command line, left to right;
4. the attributes `#[allow(NAME)]`, `#[warn(NAME)]` and `#[deny(NAME)]`
   on a function, struct, enum, top-level `let` or `var`, `impl`, trait or
   method; the innermost wins (a method's over its `impl`'s);
5. `-D warnings`, which makes every lint still at `warn` an error.

`klc build` and `klc check` read the attributes too, but only for klc's
own warnings (the second table below), and only to silence one:
`#[allow(noop_drop)]` on a function silences that warning inside it. A
name klc doesn't know is an error with a did-you-mean, in `klc build` as
in `klc lint`. Names are never removed once a klc has shipped them, so a
program that names a lint keeps building; a newer lint's name in an
attribute fails on an older klc, though; one in a `.kllint` doesn't fail
`klc build` (only `klc lint` reads it).

**`.kllint`.** A file named `.kllint` in a program's directory, or the
nearest parent that has one, sets levels for every file under it. A
child's file replaces its parent's: they are not merged. One directive per
line, and `#` starts a comment:

```text
# levels for this directory's programs
allow single_match needless_var_self
deny correctness
skip generated.kl
attributes no
```

`allow`, `warn` and `deny` take lint and group names; `skip` names files
(relative to the `.kllint`) in which nothing is reported or fixed;
`attributes no` makes a lint attribute in those files an error. An unknown
name or directive is `klc lint`'s usage error. The repository's own:
klk/.kllint (klc's sources, which take no lint attributes: the seed
compiler that builds them can't read them) and docs/guide/.kllint (this
guide's programs).

**`--fix`.** Most lints have a fix that keeps what the program does, its
output and the order of its drops included: `--fix` keeps the fixes with
which the program still compiles and the fixed warnings are gone, until
nothing more changes (at most four rounds: `while true` made `loop` can
make code after it unreachable), then writes each changed file once, whole,
as `klc fmt` does (above). A program's fixes are judged together, so they
are written together: if one of its files changed meanwhile, or one to fix
can't be written (read-only, or with other hard links), none is, and each
is left as it is (exit 1). The check is made just before writing: an edit
saved in the last moment, between that check and the rename, can still be
lost, so don't edit the files while it runs. It prints `klc lint: FILE:
fixed N (NAME K, ...)` for each file it changed, then what is left. It
never fixes a lint at `allow`, nor a skipped file.

**`_name`.** A binding that is never read but must live, a guard whose
`Drop` does its work at the end of the block, is named with a leading `_`
(`let _guard = Noisy { id: 1 };`): `unused_variable` skips it, and it is
dropped where `guard` would be. Plain `_` is different: it binds nothing
(chapter 21's `let _ = e`: a temporary is dropped at once, a place isn't
moved), which can change when a drop runs, so the fix never writes it.

The lints (`klc lint --list`; "fix": `--fix` has a machine fix):

| lint | group | default | fix | what it flags |
|---|---|---|---|---|
| `unused_result` | correctness | warn | fix | a `Result` from a call thrown away unread (`let _ = f();` drops it on purpose) |
| `unreachable_code` | correctness | warn | | a statement after a `return`, `break`, `continue`, `panic` or endless `loop` |
| `absurd_compare` | correctness | warn | | `u >= 0` on an unsigned value, `xs.len < 0`: the types decide the answer |
| `same_operands` | correctness | warn | | `x == x`, `a - a`, `c && c`: both sides are the same place |
| `self_assign` | correctness | warn | fix | `x = x;` |
| `if_same_then_else` | correctness | warn | | both branches of an `if` are the same code |
| `unused_variable` | unused | warn | fix | a `let`, `var`, `for` or pattern binding never read; fix: `_name` |
| `unused_import` | unused | warn | fix | a `use`, or a name in `use m.{...}`, that nothing needs or loads |
| `dead_code` | unused | warn | | a private function nothing calls or names |
| `unused_param` | unused | allow | fix | a parameter the body never reads; fix: `_name` |
| `redundant_cast` | clarity | warn | fix | `x as T` where `x` is already a `T` |
| `bool_compare` | clarity | warn | fix | `x == true`, `done != false` |
| `needless_var` | clarity | warn | fix | a `var` that is never changed: make it `let` |
| `needless_var_self` | clarity | warn | fix | a method takes `var self` but never changes `self` |
| `redundant_format` | perf | warn | fix | `format` inside `format`, or a call-free `format` inside `print` |
| `while_true` | style | warn | fix | `while true { ... }` is `loop { ... }` |
| `collapsible_else_if` | style | warn | fix | `else { if c { .. } }` is `else if c { .. }` |
| `needless_return` | style | warn | fix | `return x;` as a function's last statement |
| `let_and_return` | style | warn | fix | `let x = e; x` at the end of a block |
| `match_bool` | style | warn | fix | `match b { true => .., false => .. }` is an `if` |
| `single_match` | style | warn | | a `match` with one arm and `_ => {}` is an `if let` |
| `question_mark` | style | warn | fix | `let Some(x) = e else { return None };` is `let x = e?;` |
| `needless_range_loop` | style | allow | | `for i in 0..xs.len` that only reads `xs[i]`: iterate over `xs` |

klc's own warnings have names too, and `klc lint` reports them with the
others (no `--fix`):

| lint | group | what klc warns about |
|---|---|---|
| `all_zero_drop` | correctness | a value of a type with a `Drop` that can be all zero while live (chapter 11) |
| `raw_outlives_owner` | correctness | an owner dropped while a raw pointer made from it may be used (chapter 6) |
| `free_box_not_content` | correctness | `free` of a box of a `T` frees the box, not the `T` |
| `closure_never_called` | unused | a closure made as a statement and never called |
| `unused_unsafe` | unused | an `unsafe` block with nothing in it that needs `unsafe` |
| `writable_view_from_raw` | correctness | a writable view made from a raw pointer to a value that owns memory |
| `large_closure_copy` | perf | a closure holding views, copied at each call, that is large |
| `noop_drop` | clarity | `drop` or `forget` of a value that owns nothing |
| `overlapping_range_endpoints` | correctness | two range patterns that share an endpoint |
| `recursive_fmt` | correctness | a `fmt` that prints `self` the same way, calling itself |
| `wait_without_timeout` | correctness | `wait change`, or `wait` for a byte to arrive, with no timeout while interrupts are off (chapter 19) |
| `consuming_read_twice` | correctness | a `consuming` register read twice in one statement (chapter 17) |
| `useless_critical` | clarity | `critical` in a handler, where interrupts are off already (chapter 19) |
| `main_not_started` | correctness | a test lets the mock's time pass but never starts `main` (chapter 15) |
| `task_never_waits` | correctness | a loop in a task that never waits, so no other task runs (chapter 19) |
| `run_never_returns` | correctness | code after a `run` of a task that never ends, or such a `run` in a test (chapter 19) |
| `tasks_not_run` | correctness | a program with tasks and no `run`: they never start (chapter 19) |
| `wait_in_print` | clarity | a wait in a later part of a `print`, whose first parts are out already (chapter 19) |
| `lost_update` | correctness | a variable read, a wait, and the variable written, while another task writes it (chapter 19) |

A handler (`interrupt`, `every`) takes no attributes, so `klc build` can't
silence the warnings inside it; `klc lint` can, with `-A` or a `.kllint`.

**In the editor.** With `kl.lint` on (the default), the language server
shows what `klc lint --target T FILE` would report for the program you edit,
as you type, T the editor's own target (`kl.target`, this machine's unless you
change it; `klc lint` alone checks for klausscpu-linux): each lint at its
level (its default, the nearest `.kllint`, the attributes; no `-A`, `-W` or
`-D`), with its name as the problem's code and `klc lint` as its source. Unused and unreachable code (`unused_variable`,
`unused_import`, `unused_param`, `dead_code`, `unreachable_code`) is greyed
out. klc's own warnings carry their names and follow the same levels. A
program with an error shows no lint until it checks again, in every file of
it that is open: the error comes first. A lint's warning in a module that
isn't open waits until you open it (an error there, a lint at `deny` too,
is shown at the `use`). The light bulb offers each lint's fixes, those
`--fix` leaves to you as well, but a fix that could break the program
(`single_match`'s `if let`, `question_mark`'s `match` form,
`needless_var_self` on a `pub` method) only when the program with it still
checks. `needless_var_self` on a method that calls others it reports, on
`self`, takes `self` in all of them at once ("take `self` here and in
`C.get`"): alone, the call would need the `var self` it took away. Every lint also offers "allow `NAME` on `ITEM`", which writes
`#[allow(NAME)]` on its own line before the function, method, struct,
enum, trait, `impl` or top-level variable around it; not under a `.kllint`
that says `attributes no` (klk's), not inside a handler or a `test fn`, and
not where an attribute of that item, or one inside it, sets the lint (it
would win). Completion after `#[allow(`, `#[warn(` and `#[deny(` lists
every lint and group with what it flags.

## Exercises

1. Hover over `Board.switches` and `Board.leds` in a program that uses
   them. Which can be written? What happens to the error list when you
   switch the target to `klausscpu-linux` and use `Uart.tx_data`?
2. Debug the program above on the PC: stop in `area`, look at `s`, then
   step out and watch `name` in the Variables view.
3. Build it with `-g -O2` and debug it again. Which variables are still
   available, and why does the cursor jump?
4. In a program of two modules, rename a `pub fn` of one from a call in
   the other. Which files changed? Now try renaming it to the name of a
   local variable of a function that calls it: what does the message say?
5. Write `fn main(){let x=-1;if x<0{print(x*-2,"\n");}}` on one line, run
   `klc fmt --diff` on it, then `klc fmt`. Which spaces did it add, and
   which didn't it? Now put a line break after `{` and format again.
6. Lint a program of your own with `klc lint -W all`. Which warnings are
   style, and which found something? Run `klc lint --fix` on a copy, then
   `diff` the two: did the fixes change what the program prints?
