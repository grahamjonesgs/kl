# 1. Getting started

## Building klc

`klc` is written in Kl. It is built from a seed committed in the repository
(LLVM bitcode of an earlier klc), so all you need is a clang, xz and python3:

```sh
git clone git@github.com:grahamjonesgs/kl.git
cd kl
bootstrap/build.sh     # klc is build/klc, with its tools build/klc-tools beside it
```

`bootstrap/build.sh` takes about five minutes: the seed's compiler builds this
checkout's compiler, which builds itself, and the two must agree. Keep
`build/klc` and `build/klc-tools` together, and link to them rather than copy
them (`ln -s $PWD/build/klc ~/bin/klc`): klc finds its tools and the KlaussCPU
toolchain through its own path. klc carries its library inside it, so after
changing `lib/` run `klk/tools/libpin.py` and `bootstrap/build.sh` again.

The test suite, which also checks this guide, is a cargo project of its own
(it builds no compiler): `cargo test --release --manifest-path tests/Cargo.toml`
runs it against `build/klc`, or against another klc with `KLC=...`.
`klk/tools/gates.sh` is the full merge gate.

To build programs you need a clang. On the PC, `klc` uses `clang` from your
PATH for x86_64 programs. For the board and for bare metal it uses the
KlaussCPU toolchain, found in sibling checkouts (`../klausscpu-runtime`,
`../klausscpu-llvm`). The reference chapter lists the environment variables
that override each one.

## Hello, world

```kl
fn main() {
    print("hello, KlaussCPU\n");
}
```
```text output
hello, KlaussCPU
```

Save it as `hello.kl` and run it:

```sh
klc run hello.kl
```

`klc run` builds the program for the machine klc is running on and runs it.
On your PC that is x86_64 Linux, on a Mac macOS, on the board its own Linux.
The exit status is the program's: `klc run` passes it on, so a shell can test
it. Arguments for the program go after `--` (`klc run hello.kl -- one
two`); chapter 14 shows how a program reads them.

`main` takes no parameters. It returns nothing, or an `i32`, which becomes
the exit status (or a `Result`, chapter 14):

```kl exit=3
fn main() -> i32 {
    print("exiting with 3\n");
    return 3;
}
```
```text output
exiting with 3
```

`print` takes any number of values of any type, and writes them with no
separators and no newline. You add the `\n` yourself. It is built in;
there is no format string. Numbers print in decimal and strings as they
are; a struct prints with its fields, an array with its elements, and so
on for every type (chapter 5 has the whole format):

```kl
struct Point { x: i32, y: i32 }

fn main() {
    let p = Point { x: 3, y: -4 };
    print("p is ", p, ", twice: ", [p, p], "\n");
    print(true, " ", 255 as u8, " ", -7, "\n");
}
```
```text output
p is Point { x: 3, y: -4 }, twice: [Point { x: 3, y: -4 }, Point { x: 3, y: -4 }]
true 255 -7
```

`format(...)` takes the same values and gives a String instead of printing
it (chapter 5), and `assert_eq(a, b)` stops the program, printing both, if
`a` and `b` differ (chapter 15, which also has `klc test`).

## Building without running

`klc build` makes an executable and leaves it on disk:

```sh
klc build hello.kl -o hello --target x86_64-linux   # for the PC
klc build hello.kl -o hello                          # for the board's Linux
klc build hello.kl -o hello.elf --target klausscpu-none   # bare metal
klc build hello.kl --emit-ll -o -                    # print the LLVM IR
```

C files after the program are compiled and linked with it (`klc build
main.kl helpers.c -l m`; chapter 16). Other options are `-O0` to `-O3`
(clang's optimisation level; the default is `-O2`), `--leak-check` and
`--checked`, which chapter 6 explains:
`--checked` makes a slower build that panics on memory mistakes, such as
using memory after `free`, instead of carrying on. The reference chapter
has the full list.

## Targets

A *target* says what the program will run on. There are four.

| Target | Runs on | Use it for |
|---|---|---|
| `x86_64-linux` | your PC | trying out the language, testing hardware code against a mock |
| `arm64-macos` | a Mac (Apple silicon) | the same, on a Mac (chapter 14) |
| `klausscpu-linux` | the board, under Linux | real programs. This is the default target |
| `klausscpu-none` | the board, bare metal | no operating system; interrupt handlers; the UART is `print` |

Most of this guide works on all four. Where something is specific to one, it says so. Hardware
code is the main case. The register accesses compile on every target, but on the PC they go to a
mock register file and do nothing real, which makes this guide's hardware examples testable there.

Programs for the two board targets are cross-compiled on the PC. The ELF for
bare metal is for the klausscc emulator or for loading onto the board
(chapter 18).

## Running on the board

Build for the default target, copy the binary over and run it:

```sh
klc build hello.kl -o hello
scp hello root@board:/data/
ssh root@board /data/hello
```

The binary is a static Linux executable, so nothing else needs installing on
the board.

Programs that touch the hardware (`use board;`) must run **as root**. The
registers are reached through the kernel driver `/dev/klausscpu-mmio`, which
only root can open. Chapter 17 explains what the driver lets a program do.

## klc on the board itself

`klc` also runs on the board. It is installed as `/usr/bin/klc`, so you can
write, compile and run a program there without the PC:

```sh
klc build hello.kl && ./hello
klc run hello.kl
```

On the board the default target is the machine itself. `klc` uses the board's
own clang (in `/opt/llvm/bin`) and a compile takes several seconds, because
the 100 MHz CPU is compiling the runtime too. Two limits to know:

- there is no x86_64 toolchain on the board, so `--target x86_64-linux` is an
  error there. `--emit-ll` still works for any target.
- bare metal builds need a kit of start-up code and a C library that the board
  doesn't normally have. Without it klc says so and how to get it.

## Editor support

The `editors/` directory of the repository has a VS Code extension and Vim
syntax files. The extension shows klc's errors as you type, the type of what
is under the mouse (and a register's access mode and width), goes to
definitions, completes names and fields, formats the code, builds and runs
programs on the PC, the emulator and the board, and debugs them with lldb;
install it with `editors/install-vscode.sh`. Vim colours the code. Chapter
22 covers both, `klc fmt`, which puts a file in Kl's one layout (`klc fmt
hello.kl`), and `klc build -g`, which puts debug information in a program.

## What an error looks like

```kl fail
fn main() {
    let a: i32 = 1;
    let b: i64 = 2;
    let c = a + b;
}
```
```text error
error: mismatched types for `+`: i32 and i64 (convert one with `as`)
```

Each error shows `file:line:col`, the source line and a caret under the
problem. klc goes on past an error where it can, so you see several at once.

## Exercises

1. Write a program that prints your name and exits with status 7. Run it with
   `klc run` and check the status with `echo $?`.
2. Run the `fail` example above, then fix it with `as`. What does the
   message tell you to do?
3. Build hello world with `--emit-ll -o -` and find the string "hello,
   KlaussCPU" in the output. *(Hint: look for a global constant.)*
