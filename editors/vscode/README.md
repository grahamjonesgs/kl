# Kl for VS Code

Highlighting, klc's language server and formatter, build and run commands, and
debugging with lldb-dap on this PC or Mac, on the klausscc emulator and on the
board's Linux. Plain JavaScript on the VS Code API and Node's built-ins:
no npm, no build step.

- **Language server** (`klc lsp`): errors and warnings as you type (with
  related locations), hover, go to definition, find references, completion
  (also after `.`), the outline. The checker uses the current target (which
  registers Linux allows, whether `interrupt` handlers are allowed). When
  the klc binary changes (`bootstrap/build.sh` installing a new
  `build/klc`), the server restarts on the new one within a few seconds
  (`kl.restartOnKlcChange`). With the default `kl.klcPath`, the klc is the
  checkout's `build/klc`, the Kl klc (see "The Kl klc" below). (Until h2,
  when the klc recorded at install was the Rust klc, the newer of its release
  and debug builds ran and both were watched: 0.5.3.)
- **Formatting** (0.4.0): Format Document, Format Selection and
  `editor.formatOnSave` run `klc fmt` through the language server (Kl's
  one layout: the guide's chapter 22). A file with syntax errors isn't
  formatted; edits computed for an older version of the file are dropped.
- **Rename, signature help and quick fixes** (0.5.0): F2 renames what the
  name refers to in every file of the program (files not open included);
  when klc refuses (a built-in, a library's item, a clash), VS Code shows
  its message. Since 0.5.1 a rename isn't applied if an open file it
  changes was edited while klc worked. Signature help appears on `(` and `,`. The light bulb
  (Ctrl+.) offers the checker's mechanical fixes: `unsafe { }` around a
  call, `let` to `var`, a misspelled name, `use m;`, `pub` in a module, and
  more (the guide's chapter 22).
- **f64** (0.5.4): `f64` and float literals (`1.5`, `2.5e-3`) are
  highlighted; completion after `x.` on an f64 lists its methods, after
  `f64.` its constants; the debugger shows an f64 as Kl prints it inside a
  value (`2.0`, `1e300`).
- **Ranges** (0.5.5): the range types `Range` and `RangeInclusive` are
  highlighted as the built-in types are; completion after `r.` on a range
  lists its fields and methods; the debugger shows a range as Kl prints
  it (`0..10`, `0..=255`).
- **C globals** (0.5.6): `extern` is highlighted before `let` and `var`
  (`extern var counter: i32;`, a variable C defines), as before `fn`;
  hover on one shows `extern var counter: i32` and its C name.
- **C unions and bitfields** (0.5.7): `union` is highlighted before a
  union's name, and `bits` in a bitfield (`mode: u8 bits 3`); hover on a
  union or bitfield struct shows its fields with their widths, size and
  alignment, completion after `u.` lists a union's fields (a bitfield's
  detail `u8 bits 3`).
- **Generics** (0.6.0): `impl<T>` is highlighted as `impl`, the eight
  bounds (`Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`,
  `Display`) as types; hover on a generic item shows its type parameters
  and bounds, on a call its type arguments (`T = i64`), on a type
  parameter its bounds; completion offers the bounds after `T:`, type
  parameters as types (also while a signature is being typed), after
  `Stack.<i64>.` the type's items, and after `s.` on an instance the
  methods whose bounds it meets; signature help works after `f.<T>(`;
  `f.<T>(` is highlighted as a call; F2 renames a type parameter; the
  light bulb adds a missing bound; Go to Symbol in Workspace (Ctrl+T)
  lists the program's declarations. The debugger names instances as
  written (`b max<i64>`, `Stack<i64>`).
- **Traits** (0.7.0): `trait` (only before a name) is highlighted as a
  keyword with the trait's name as a type's declaration, `impl ... for`
  headers colour `impl` and `for`, `derive` and the traits it names are
  highlighted inside `#[derive(...)]`, and the prelude's trait names
  (`Copy`, `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`,
  `Display`, `Drop`) and `Formatter` as types. Go to Implementation
  (Ctrl+F12, the extension's provider for the language server's
  `textDocument/implementation`): from a trait (or a bound, an `impl`
  header) to its `impl`s and derives, from a trait's method (or a call in
  generic code) to each `impl`'s, from a call on a known type to the
  method that answers it, from an `impl`'s method to the trait's
  declaration, and from `==`, `<`, `print`, `drop`... of a type with its
  own `impl` to the function it runs. The language server also shows a
  trait's methods and what answers a call in hovers, completes trait
  methods after `x.`, `Shape.` and `T.`, traits after `impl ` and in
  `#[derive(`, and an `impl`'s missing methods, renames a trait's method
  in the trait, every `impl` and every call, and lists traits and
  `impl`s in the outline (the guide's chapter 22).
- **Automatic drop** (0.8.0): `drop` and `forget` are highlighted as
  built-ins. The language server's hover on a local that owns says where
  it is dropped (at the end of its block, at a `return`, ...) or that it
  is moved on every path; the escape warning (a raw pointer made from a
  local that is then dropped) offers `forget(x);` and `drop(x);`.
- **Generic traits** (0.9.0): milestone I's forms are highlighted: `where`
  after a signature or an `impl` header, `type Item;` and `type Item = u64;`
  in a trait or an `impl` (`let` there is a keyword already), the prelude's
  conversion traits `From`, `Into`, `TryFrom` and `TryInto` as types, and the
  `as` of a qualified form `<T as ops.Add>.Output`. The language server
  and `klc fmt` know generic traits, associated types and constants,
  operators on your own types and conversions (the guide's chapters 11
  and 12).
- **Generic traits, the review's fixes** (0.9.1): `where` is highlighted
  wherever it starts a predicate (`-> T where T: Copy {`, `impl Tr for V
  where T: Copy`) or ends a line, and no longer in a variable's `where +=
  1;`. The language server's hovers, completion, rename, signature help,
  outline and quick fixes cover milestone I's forms (the guide's chapter
  22).
- **Iteration** (0.10.0): the prelude's `Iterator` is highlighted as a
  type. The language server's hover and go to definition on a `for`'s `in`
  over an iterator show the `next` it calls, `Item = ` is completed inside
  `Iterator<`, and `into_iter()` has a hover (the guide's chapters 12 and
  22). The borrowing iterators' built-in methods (milestone LT2: `iter()`,
  `iter_mut()`, `bytes()`, `copied()`, `cloned()`) are completed where they
  apply and have hovers that show what the call makes (`xs.iter() ->
  iter.Iter<i64>`), and go to definition opens klc's code for them; a
  type's arguments, an adapter's held iterator and a `filter` closure's
  read-in-place parameter have hovers; quick fixes write "collect
  `String`s" and `(*w).len` where the edited program has no new error
  (milestone LT3b; the server's, any extension version).
- **Closures** (0.11.0): `move` before a closure's `|` and the prelude's
  `Fn`, `FnMut` and `FnOnce` are highlighted. The language server's hover
  on a closure shows its type, its kind and how it captures each variable
  (and whether it is a view closure), on a function whether it only calls
  its closure parameters; signature help covers calls of closures, go to
  definition from a closure local's use goes to the closure, rename and
  references cover captured variables, and the quick fixes add `move` (only
  where it changes no write), copy a variable into a `let`, or write `var f
  = f;` (the guide's chapters 7 and 22). lldb shows a closure's captures by
  name in its body (`kl_lldb.py`).
- **Collections** (0.12.0): the prelude's `FromIterator` and
  `DoubleEndedIterator` are highlighted as types. The language server
  completes the growable vector's methods on a `[dyn]T` (`push`, `pop`,
  `insert`, `remove`, ...), with their hovers, signature help and go to
  definition (lib/slice.kl's helper), and `collect`, `partition`, `rev`
  and the other `DoubleEndedIterator` methods on iterators (the guide's
  chapters 12 and 22).
- **Trait objects** (0.13.0): `dyn` before a trait's name is highlighted.
  The language server completes the traits that can be `dyn` after `box
  dyn `, `*dyn ` and `*const dyn `, and a trait object's methods after
  `.` (a `box dyn Iterator`'s every `Iterator` method); hover and go to
  definition on a call through one show the trait's method; the quick
  fixes insert `box ` where a `box dyn` is expected and write `drop(b)`
  for `free(b)` of one (the guide's chapters 11 and 22). lldb shows the
  value behind a trait object, found through its vtable (`kl_lldb.py`).
- **View structs** (0.14.0): the mark of a struct or enum that holds
  views (`struct Lexer<'a>`) is highlighted as a label is. The language
  server's hover says whether a struct is a view struct (its `str` fields
  may view text it doesn't own) or holds static text, what a method's
  result views (what `self` holds, or `self` itself) and what a local
  holding one views; its quick fixes mark a struct whose field is a view
  and delete a lifetime written where only the declaration takes one
  (the guide's chapters 6 and 21).
- **The Kl klc** (0.16.0): the compiler and its tools are the Kl
  programs `klc` and `klc-tools` that `bootstrap/build.sh` installs in the
  checkout's `build/` (SELF_HOSTING_PLAN §76). `install-vscode.sh` records
  `build/klc` when it is there; the server runs it and restarts when it is
  rebuilt (`klc lsp` runs `klc-tools` beside it). A klc in `<kl>/build/`
  finds `lldb-dap` and `klausscc` in the checkouts beside `<kl>`. Since 0.16.1 the output channel warns,
  when the server starts, if `build/klc` is stale: its `BUILD-INFO` names
  other sources than the checkout's `klk/`, `lib/` and `runtime/klrt.c`
  (klc embeds its library, so an edit of `lib/` needs `bootstrap/build.sh`
  before klc sees it). Since 0.16.2, when `kl-install.json` (written by an install
  from before h2) names the retired Rust klc, `<kl>/target/release/klc` or
  `target/debug/klc`, the extension warns (a message and the output channel) and runs
  `<kl>/build/klc` in its place when it is built: run `bootstrap/build.sh` and
  `editors/install-vscode.sh` again, and delete those two binaries.
- **Lifetimes** (0.15.0): lifetimes (`*'a const T`, `str<'a>`,
  `'static`) and loop labels (`'outer: loop`, `break 'outer`) are told
  apart: by the grammar (a label is after `break` or `continue` or before
  `: loop`, `: while`, `: for` or `: {`), and by the language server's
  semantic tokens (`lifetime`, `label`). A quote is no longer closed as
  you type it (`'a` is as often a lifetime as a character's start). The
  language server's hover on a function shows its signature with every
  lifetime, the elided ones named as you would write them (`fn src<'a,
  'b>(p: *'a const Lexer<'b>) -> str<'_>`, `'_` for held elision); on a
  lifetime, what declares it and its bounds. Go to definition, find
  references and rename (F2) work on a lifetime within what declares it
  (a function, an `impl`, a struct with the `impl`s that name its
  lifetime) and on a label; rename refuses `'static`, `'_` and a name
  already a lifetime there. The quick fix "name the lifetime the result
  lives for" answers the error of a function returning a view of one of
  several parameters (the guide's chapters 6 and 22).
- **Lints** (0.17.0): `klc lint`'s warnings as you type, each with its
  lint's name as its code (`unused_variable`, `dead_code`, ...; source
  `klc lint`); unused and unreachable code is greyed out. Each lint's level
  is `klc lint`'s for the program: its default, the nearest `.kllint`, the
  `#[allow]`, `#[warn]` and `#[deny]` attributes around it (a lint at
  `deny` is an error). klc's own warnings (`all_zero_drop`, ...) carry
  their names too and follow the same levels. A program with an error
  shows no lint until it checks. The light bulb offers each lint's fixes
  (some only when the program with the fix still checks) and "allow `NAME`
  on `ITEM`", which writes `#[allow(NAME)]` on its own line before the
  function, method, type, trait, `impl` or variable around the warning
  (not under a `.kllint` that says `attributes no`, as klk's, nor where
  that item's own attribute sets the lint). Completion
  after `#[allow(`, `#[warn(` and `#[deny(` lists the lints and groups.
  `kl.lint: false` turns lints off (`klc check`'s diagnostics alone). The
  server's part works with any extension version; the setting and the
  greying need 0.17.0 (the guide's chapters 21 and 22).
- **A Mac** (0.18.0): the extension works on a Mac (Apple silicon) with a klc
  built there (`arm64-macos`): see "On a Mac". `kl.target`'s default is now
  `auto`: the machine the extension runs on for checking, running, testing and
  debugging, and the board's Linux for Kl: Build, as plain `klc build`
  on every machine. (Before, Kl: Build with no target set built for x86_64-linux;
  choose that target to have it so. A saved task `{"type": "kl", "action": "build"}`
  changes too: give it `"target": "x86_64-linux"` if something else, such as a
  hand-written `lldb-dap` configuration, uses its program.) When klc isn't found, the
  message says where it was looked for and what to do.
- **Renaming a module** (0.19.0): F2 on a module's name (in `use shapes;`,
  or before the dot in `shapes.area`) renames its file and every `use` and
  name that says it, in every folder. Renaming a `.kl` file in the explorer
  changes the `use`s too. When klc can't do it safely, F2 shows why and
  changes nothing; the explorer renames the file, and a message says why the
  `use`s weren't changed. A file moved to another folder isn't followed. F2
  also renames your own devices, registers and their fields.
- **Target** in the status bar (`auto`, `x86_64-linux`, `arm64-macos`,
  `klausscpu-linux`, `klausscpu-none`) while a `.kl` file is active; click it to change
  `kl.target` (in the workspace settings when a folder is open, else the
  user settings).
- **Commands** (Command Palette, on the active `.kl` file, saved first),
  run as tasks in the terminal panel with the `$kl` problem matcher:

  | Command | this machine (`auto`, `x86_64-linux`, `arm64-macos`) | klausscpu-linux | klausscpu-none |
  |---|---|---|---|
  | Kl: Build | `klc build` (-O2) for the target set; `auto`: for klausscpu-linux | the same | the same, `.elf` |
  | Kl: Run | `klc run` | as Run on board | build, then `klausscc -i ELF --emulate` |
  | Kl: Run (checked) | the same with `--checked` | | |
  | Kl: Run on board | build for klausscpu-linux, `scp` to `kl.board.remoteDir`, `ssh -t` to run it | | |
  | Kl: Run tests | `klc test` (each `test fn`) | `klc test` on this machine (the board's own klc runs them there) | `klc test --target klausscpu-none` (klausscc) |
  | Kl: Debug | see Debugging | | |
  | Kl: Select Target, Kl: Restart Language Server | | | |

  Builds go to `<file's dir>/.kl-build/<target>/<name>` (add `.kl-build/`
  to your `.gitignore`). On the emulator, `klausscc --emulate` prints the
  UART output when the program halts (limit: `kl.emulatorMaxInstructions`).
  With `kl.runArgs` set, Run on the PC or Mac builds and runs the program itself
  with them. A run's terminal is the program's standard input (`os.read_line`;
  on the board through `ssh -t`), and takes the focus when the run starts
  (0.2.9).
- **Tests** (0.3.0): Kl: Run tests runs `klc test` on the file; a failing
  test's line, `FAIL  NAME (FILE:LINE:COL: message)`, goes to the Problems
  view at the panic (or the test) through the `$kl-test` problem matcher.
  A **Run test** code lens above each `test fn` runs that test alone
  (`--filter NAME --exact`). `kl.runArgs` are the tests' arguments.

## Install

From the kl checkout:

```
editors/install-vscode.sh            # or --dry-run to see what it would do
```

It packages this folder as `target/kl-language-<version>.vsix`
(editors/make-vsix.py, plain Python: no node or vsce) and installs it with
`code --install-extension`. Then Command Palette: "Developer: Reload
Window". Run it again after changing the extension. VS Code loads only the
extensions recorded in its `extensions.json`, which the install updates: a
folder or symlink put in `~/.vscode/extensions` by hand is marked obsolete
and ignored, so the script moves any such old `local.kl-language-*` to
`~/.cache/kl-vscode-old/`. For Remote-SSH, run the script in the remote
window's terminal, in the remote machine's checkout (its klc is then
recorded), or install the same `.vsix` in the remote window with
"Extensions: Install from VSIX...". `CODE=/path/to/code` names another
VS Code.

For debugging, also install the **LLDB DAP** extension
(`llvm-vs-code-extensions.lldb-dap`; with Remote-SSH, on the remote host).

## On a Mac

macOS 14 or later, Apple silicon. Needs Apple's command-line tools
(`xcode-select --install`) or Xcode; Xcode 16 or later for debugging.

```
bootstrap/build.sh                   # klc for the Mac, at build/klc
editors/install-vscode.sh            # works in macOS's bash; uses the `code` inside
                                     # /Applications/Visual Studio Code.app if PATH has none
```

- **lldb-dap** for the Mac's own programs is `kl.lldbDapPath`, else what
  `xcrun -f lldb-dap` prints (Apple's: its debugserver is signed to debug),
  else PATH's. For KlaussCPU's targets it is klausscpu-llvm's, as on the PC.
- The debug information is in `.kl-build/arm64-macos/<name>.dSYM`; if clang
  left none, the Kl output says so.
- **Remote-SSH**: with VS Code on the Mac connected to the PC, the extension
  runs on the PC (`"extensionKind": ["workspace"]`), and everything is the
  PC's: klc, the target `auto`, lldb-dap. It must be installed there. The
  Mac's user settings apply in that window too: set a path that is one
  machine's in the settings' Remote tab, and so `kl.target` if you chose
  `arm64-macos`, which the PC can't build.

## Settings

| Setting | Default | |
|---|---|---|
| `kl.klcPath` | `klc` | klc (a path, `~` allowed, or a name on `PATH`). When it is `klc` and there is no klc on `PATH`, the klc of the checkout `install-vscode.sh` ran from (recorded in `kl-install.json` in the installed copy: `build/klc` if `bootstrap/build.sh` made it, which is run and watched for restarts). An explicit setting runs and watches only that file. |
| `kl.restartOnKlcChange` | `true` | Restart the language server when the klc binary changes. |
| `kl.target` | `auto` | The target for checking, building, running, debugging. `auto`: this machine (`x86_64-linux` or `arm64-macos`), and the board's Linux for Kl: Build. |
| `kl.watchdogSeconds` | unset | How long the language server lets its checker work on one step (an analysis, a request) before it stops it and goes on: the file's analysis then says "klc's checker took more than N s on this file and was stopped" until its text changes, and a stopped request is answered with an error. Seconds; `0` turns the watchdog off. Unset: 60 s, or 10 times the file's last analysis if that is longer, and off on the KlaussCPU board (a value set here applies on the board too). Longer than a day (86,400 s) counts as a day. The environment variable `KLK_LSP_WATCHDOG` (seconds) overrides it; set it to `0` (or this setting) while debugging the server's worker with lldb, which the watchdog would otherwise stop. The server restarts when the setting changes. |
| `kl.buildArgs` | `[]` | More klc arguments for every build (Build, Run, Run on board, Debug): the program's C files, relative to its folder, and libraries (`["helpers.c", "-l", "m"]`). Set it for the program's folder. |
| `kl.runArgs` | `[]` | The program's arguments (Run, Run on board, Debug; not bare metal). |
| `kl.board.host` | `root@192.168.68.59` | The board's ssh destination. |
| `kl.board.sshKey` | `~/.ssh/klausscpu_board_ed25519` | Its key (empty: ssh's defaults). ssh runs with `BatchMode=yes`, so the key must work without a prompt. |
| `kl.board.remoteDir` | `/tmp` | Where programs are copied on the board. |
| `kl.board.lldbServer` | `lldb-server` | lldb-server on the board (see klausscpu-llvm `llvm/lib/Target/KlaussCPU/LLDB_SERVER.md`). |
| `kl.lldbDapPath` | empty | Empty: `klausscpu-llvm/build/bin/lldb-dap` next to the kl checkout that `kl.klcPath` resolves into, else `lldb-dap` on `PATH`. A stock lldb-dap does not know KlaussCPU. A Mac's own programs: Xcode's (see "On a Mac"). |
| `kl.klaussccPath` | empty | Empty: `klausscc/target/release/klausscc` next to the kl checkout, else `klausscc` on `PATH`. |
| `kl.emulatorMaxInstructions` | `0` | Run on the emulator: `--max-instructions` (0: klausscc's default, 50 million). |
| `kl.debug.port` | `1234` | The gdbserver port (klausscc's on this machine, lldb-server's on the board). |

If klc can't be found or started, a notification and the "Kl" output channel
say why, where it was looked for, and what to do. The server's stderr and the
client's log are in that channel too.

## Tasks

The commands' tasks are also provided under "Tasks: Run Task" → kl, and
can be put in `tasks.json`:

```json
{
  "type": "kl",
  "action": "runOnBoard",
  "file": "${workspaceFolder}/blink.kl",
  "args": ["--fast"],
  "problemMatcher": ["$kl"]
}
```

`action`: `build`, `run`, `runChecked`, `runOnBoard` or `test`; `file`
(default `${file}`), `target` (default `kl.target`), `args`, `checked`,
`filter` (`test`: the tests whose name contains it). A `test` task's problem
matchers are `$kl` and `$kl-test`.

## Debugging

Set breakpoints in the `.kl` file and use **Kl: Debug** (the active file
and the current target), or a launch configuration of type `kl` (Run and
Debug → create a launch.json → "Kl (lldb-dap)", or the snippets):

```json
{
  "type": "kl",
  "request": "launch",
  "name": "Kl: debug bare metal on the emulator",
  "program": "${file}",
  "target": "klausscpu-none",
  "stopOnEntry": false
}
```

Attributes: `program` (the `.kl` file), `target` (default `kl.target`),
`args`, `stopOnEntry`, `checked`, `port`, `board` (below), and
`initCommands` and other lldb-dap attributes, which are passed on. The
extension builds the program with `klc build -g` (so at -O0) and turns the
configuration into an `lldb-dap` one; build errors go to the Kl output, the
Problems view and a notification, and the debug start is abandoned. It
always passes `debugAdapterExecutable` (the lldb-dap above) and loads
`lldb/kl_lldb.py` (lldb formatters for Kl's strings, slices, unions and f64)
with `command script import`.

- **This machine** (`auto`, `x86_64-linux`, `arm64-macos`): lldb-dap launches
  the program (`.kl-build/<target>/<name>`), with `args`, in the file's
  directory. The other machine's target means this one (the Kl output says
  so), so a `launch.json` works on the PC and on a Mac.
- **Bare metal on the emulator** (`klausscpu-none`): it starts
  `klausscc --input <name>.elf --gdbserver PORT`, waits for its "waiting
  for a debugger" line, and attaches (`target create`, `gdb-remote PORT`).
  The program's UART output is in the "Kl: emulator" terminal, and typing
  there feeds the UART. klausscc is stopped when the session ends.
- **The board's Linux** (`klausscpu-linux`): it copies the program to
  `kl.board.remoteDir` with scp, starts
  `ssh -tt HOST lldb-server gdbserver 0.0.0.0:PORT <program> <args>`, waits
  for lldb-server to start listening, and attaches
  (`gdb-remote <board>:PORT`). lldb-server's own output is in the
  "Kl: board lldb-server" terminal; the program's output comes through lldb
  (the Debug Console). The ssh is stopped when the session ends (which
  hangs up lldb-server on the board). Needs lldb-server on the board and a
  kernel with ptrace single step (see the runtime's DEBUGGING.md).
- **Bare metal on the real board over JTAG** (`klausscpu-none` with
  `"board": true`): checked in VS Code on the board on 2026-11-24 (a
  breakpoint, variables, step over, a watchpoint). Like klausscpu-runtime's
  `debug/board-gdbserver.sh`: `klausscc --input ELF --gdbserver PORT --board -s`
  loads the program over the UART halted at its entry and serves core 1.
  The board's flash image has the debugger built in. Reload it first
  (`openFPGALoader -b nexys_a7_100 -r`) so the boot loader, not Linux, has
  the UART. It needs a klausscc built with `--features board`
  (`kl.klaussccPath`), and Vivado's hardware manager closed. The program's
  output goes to the console UART, not the terminal.

A `-g` build has both Kl's `main` and the C `main` that calls it, so a
function breakpoint on `main` resolves twice; line breakpoints are simpler.

## Tests (without VS Code)

`editors/vscode-test/run.sh` (needs gjs, GNOME's JavaScript; there is no
node here): every .js file compiles; unit tests of the pure parts (LSP
framing, quoting of the board commands, the diagnostics parser, tool
lookup, task commands) and of the extension on a Mac and on the PC with a
fake host (test-host.js: tasks, the server's target, debug configurations,
messages); and an end-to-end test that activates the
extension against a stub of the vscode API with the real `klc lsp`
(build/klc, the Kl klc `bootstrap/build.sh` installs; KL_E2E_KLC names
another), klc `-g` builds, klausscc's gdbserver and
klausscpu-llvm's lldb-dap: it checks diagnostics, hover, definition,
references, symbols, completion while typing, the target switch, the
Build task, a build error stopping a debug start, and that lldb-dap, given
the configurations the extension makes for this PC and for bare metal on
the emulator, stops at a line breakpoint in the .kl file, shows the locals
(a String, a str, an enum, a slice's elements, a tagged union, a struct)
and steps with `next`.

## Not tested

Inside VS Code itself: the stub stands in for the vscode API, so how VS
Code treats what the extension registers (the `kl` → `lldb-dap` type
switch, the problem matcher, the task panel, the status bar, the
pseudo-terminals) has not been seen. The board's Linux (scp, ssh,
lldb-server) and the JTAG path have not been run at all. On a Mac, klc's
side has been run (the task commands, `klc lsp`, the `-g` build, the install
script with a stand-in for `code`), but neither VS Code nor lldb-dap.
