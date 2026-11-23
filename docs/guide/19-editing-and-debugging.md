# 19. Editing, building and debugging in VS Code

The `editors/vscode` extension makes VS Code a Kl IDE: errors as you type,
hovers that show types and registers, go to definition, completion, an
outline, build and run commands for the PC, the emulator and the board, and
source-level debugging on all three targets. Two pieces of klc do the work
underneath, and both work without VS Code:

- `klc lsp`, a language server: the editor sends it your text as you type,
  and it runs the whole compiler front end on it (types, ownership and
  borrows) and answers questions about it;
- `klc build -g`, debug information: the line of every instruction, the
  variables and the types, so lldb can stop on a line and show your locals.

## Installing

You need klc built, and for debugging klausscpu-llvm's lldb-dap (stock
lldb-dap doesn't know KlaussCPU) and VS Code's **LLDB DAP** extension
(`llvm-vs-code-extensions.lldb-dap`, from the marketplace; with Remote-SSH,
on the remote host).

```sh
cargo build --release              # klc, at target/release/klc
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
| `kl.klcPath` | `klc` | klc; `klc` means the one on PATH, else the installing checkout's |
| `kl.restartOnKlcChange` | `true` | restart the language server when klc is rebuilt |
| `kl.target` | `x86_64-linux` | the target for checking, building, running and debugging |
| `kl.buildArgs` | `[]` | more klc arguments for every build: the program's C files and libraries (`["helpers.c", "-l", "m"]`; chapter 13) |
| `kl.runArgs` | `[]` | the program's arguments |
| `kl.board.host` | `root@192.168.68.59` | the board's ssh destination |
| `kl.board.sshKey` | `~/.ssh/klausscpu_board_ed25519` | its key (ssh runs in batch mode: no password prompts) |
| `kl.board.remoteDir` | `/tmp` | where programs are copied on the board |
| `kl.board.lldbServer` | `lldb-server` | lldb-server on the board |
| `kl.lldbDapPath`, `kl.klaussccPath` | empty | empty: found next to the checkout, else on PATH |
| `kl.debug.port` | `1234` | the gdbserver port |

The "Kl" output channel shows what the extension runs and the language
server's messages; look there first when something doesn't start.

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
- **Go to definition** (F12) and **find references** (Shift+F12) work for
  functions, methods (from a call `p.len()` or `Point.new(...)`), structs
  and fields, enums and variants, locals, constants,
  devices, registers and register fields. A module's items (chapter 10) open
  in the module's file, and the registers of `use board;` in a read-only
  copy of klc's built-in `lib/board.kl`.
- **Completion** offers the names in scope (locals, functions, types,
  devices), the built-in functions, types (`Option`, `Result` too), the
  variants `Some`, `None`, `Ok`, `Err`, and keywords. After a `.` it
  offers what can follow: a struct's fields and the methods its value can
  call (through pointers too; another module's private ones left out), an
  `Option`'s or `Result`'s methods, `len` and `cap`, an enum's variants and functions (`Mode.`), a type's
  associated functions (`Point.`, `shapes.Rect.`), a device's registers (`Board.`),
  a register's fields (`Board.switches.`) and a module's `pub` items with
  their signatures and doc comments (`shapes.`), even while the line
  doesn't parse yet. After `use ` it offers the modules there are: the
  `.kl` files next to yours and klc's libraries.
- **Modules**: the server reads a module from its open editor if it has one
  (unsaved changes included), else from the disk. A problem in a module
  shows in the module's editor when it is open, else on the `use` line that
  brings it in, with a link to the place. A file without `fn main` is
  checked as a module: with the program that uses it, when that is open
  too (so the devices of the program's `use board;` are there).
- **The outline** (and Go to Symbol, Ctrl+Shift+O) lists the functions,
  methods (as `Point.len`), structs and their fields, enums and their
  variants, devices with their
  registers, top-level variables and handlers.

The server rechecks the whole program on every change; for a thousand lines
that takes a few milliseconds. There is no rename, formatting or signature
help yet.

## Building and running

The commands (Command Palette, "Kl: ...") work on the active file, which
they save first. They run as tasks in the terminal panel, and errors from
the build land in the Problems view with a link to the line.

| Command | x86_64-linux | klausscpu-none | klausscpu-linux |
|---|---|---|---|
| Kl: Build | `klc build` | `.elf` for the emulator or the board | the board's Linux |
| Kl: Run | `klc run` | build, then `klausscc --emulate` | as Run on board |
| Kl: Run (checked) | as Run, with `--checked` | | |
| Kl: Run on board | | | build, `scp` to the board, run it over `ssh` |
| Kl: Run tests | `klc test` | `klc test --target klausscpu-none` (on the emulator) | `klc test` on the PC (the board's klc runs them there) |

A run's terminal is the program's: `kl.runArgs` are its arguments, and
what you type there is its standard input (`os.read_line`, chapter 11),
on the board too (`ssh -t` gives it a terminal); the terminal takes the
focus when the run starts. The programs go to `.kl-build/<target>/` next
to the source (add `.kl-build/` to your `.gitignore`). The same tasks can go in `tasks.json`
with `"type": "kl"`; editors/vscode/README.md shows how.

### Tests

"Kl: Run tests" runs the active file's tests (chapter 12) with `klc test`.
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
parameters and top-level variables, and the types. With `-g` klc compiles at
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
`None`, `Ok(42)`, `Err(Bad)`, under their types' names, `Option<i64>`), and
`u8` as a number. In the Debug Console you can type lldb
commands (`frame variable`, `memory read`, `watchpoint set variable x`);
expressions use C syntax (`p p.x + 1`), and calling functions from them
doesn't work on KlaussCPU.

A method is named as it is written after its type: `Point.len` in a
backtrace (`shapes.Rect.area` for a module's type), and `b Point.len` or
`breakpoint set --name Point.len` stops in it. As for any function, a
breakpoint by name stops before the parameters are stored, so `self`
shows its value from the first line on. A method nothing calls isn't in the
program, so there is nothing to stop in. One clash of names is possible:
the program's `Counter.bump` (a method) and a function `bump` of a module
named `Counter` (used by another module) are both `Counter.bump` to the
debugger; their symbols differ, so the program is right, but a breakpoint
by that name stops in both. Rename one, or break by file and line.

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

**This PC** (`x86_64-linux`). lldb-dap starts the program. Everything works:
breakpoints, stepping in, over and out, the call stack, locals and globals,
watchpoints, and the program's output in the terminal.

**Bare metal on the emulator** (`klausscpu-none`). The extension starts
`klausscc --input prog.elf --gdbserver PORT` and attaches lldb-dap to it.
The program's UART output is in the "Kl: emulator" terminal, and typing
there feeds the UART. Breakpoints (unlimited), stepping, the call stack,
locals and two hardware-style watchpoints work. Single steps never enter an interrupt handler (a pending interrupt is
taken on the next continue). The debugger doesn't read device registers
(`0xF000_0000` up), because some reads have effects: look at the values in
your variables instead. The emulator stops when the session ends.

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
entry and serves core 1 over the board's USB-JTAG. It needs a `DEBUG_EN=1`
bitstream, a klausscc built with `--features board` and Vivado's hardware
manager closed (klausscpu-runtime's DEBUGGING.md, "The board"). The
program's output goes to the console UART. Untested from VS Code.

### Without VS Code

The same sessions from the lldb command line, with klausscpu-llvm's lldb:

```sh
# This PC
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

## Vim and other editors

Vim keeps syntax highlighting only (`editors/vim`). Any editor with an LSP
client can use `klc lsp` (stdin and stdout; the target goes in the
initialization options as `{"target": "klausscpu-linux"}`):
`editors/vim/README.md` has a configuration for Neovim's built-in client and
for vim-lsp, untested. Debugging needs no editor: the lldb commands above
work in any terminal.

## Exercises

1. Hover over `Board.switches` and `Board.leds` in a program that uses
   them. Which can be written? What happens to the error list when you
   switch the target to `klausscpu-linux` and use `Uart.tx_data`?
2. Debug the program above on the PC: stop in `area`, look at `s`, then
   step out and watch `name` in the Variables view.
3. Build it with `-g -O2` and debug it again. Which variables are still
   available, and why does the cursor jump?
