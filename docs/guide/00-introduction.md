# 0. Introduction

Kl is a small compiled language for programming the KlaussCPU board: a custom
64-bit CPU on a Nexys A7 FPGA board, with LEDs, slide switches, a 7-segment
display, two RGB LEDs and a UART. Its syntax is close to Rust's, and so is
its memory model, simpler: there is no garbage collector, each piece of heap
memory has one owner, and the owner gives the memory back automatically where
its scope ends (RAII), with `free`, `drop` and `defer` for releasing it
earlier. The compiler checks ownership as Rust does, with lifetimes to write
only where a signature needs them: the pointers and slices that borrow memory can't outlive it or watch it
change (chapter 6).

The compiler is `klc`. It is written in Rust, turns Kl into LLVM IR, and
asks clang to produce the executable.

This guide is for someone who already programs in C, Python or Rust. It
explains Kl's own ideas and the hardware, not what a loop is.

## What Kl is for

Kl exists to make hardware programs pleasant and hard to get wrong. The
board's devices are *typed registers*, and the compiler checks every access
against the register's declaration. Here is a complete program that lights
the LEDs from the switches (the slide switches read as 16 bits, and so do the
LEDs):

```kl hw switches=0x00a5
use board;

fn main() {
    Board.leds = Board.switches;       // read one register, write another
    print("LEDs: ", Board.leds, "\n");
}
```
```text output
LEDs: 165
```

`use board;` brings in the board's devices. `Board.switches` is read-only,
and `Board.leds` is read-write, so this compiles. These do not:

```kl fail hw
use board;

fn main() {
    Board.switches = 1;
}
```
```text error
error: `Board.switches` is read-only, so `Board.switches` can't be written
```

You find out when you compile, not when the board does something odd. The
same source runs in three places:

- under **Linux on the board**, where a small kernel driver does the register
  accesses;
- **bare metal**, with no operating system, where Kl accesses the registers
  directly;
- on **your PC**, against a mock that logs every register access, so you can
  test hardware code without the board.

Kl is also a general-purpose language: integers, structs, arrays, strings,
function values, enums with data, and `match`. Most of this guide is about
that part, because most of a hardware program is ordinary code.

## How this guide works

Each chapter introduces a few ideas, code first, then the explanation, and
ends with two or three exercises. The exercises come with hints and no
solutions: write the program and run it.

**Every complete code block in this guide is compiled by `cargo test`**, and
run where that means something, so the examples match the compiler. The
blocks are written like this:

- a plain `kl` block is a whole program. Where it prints something, the
  output follows in a `text output` block, and the test checks it exactly.
- a `kl fail` block is a program the compiler must reject, followed by the
  real error message (just the message; klc also shows the file, line and
  column, and the source line with a caret).
- a `kl fragment` block is a few lines that are not a whole program. These
  are not tested.
- hardware programs run on the PC against the mock, with the switches or
  registers set up as the example says.

Blocks like this one are shell commands, and are not tested:

```sh
klc run hello.kl
```

If you want the exact mechanics of the test blocks, they are described at the
top of `tests/guide/mod.rs`.

## Conventions

- `klc` means the compiler. If you built it from source (`bootstrap/build.sh`,
  which needs only xz and clang) and haven't put it on your PATH, read `klc` as
  `build/klc`. (The Rust klc, `cargo build --release`'s `target/release/klc`,
  gives the same results; it is kept for comparison until it is retired.)
- "The board" means the KlaussCPU on the Nexys A7 running Linux.
- Integers are 64-bit unless a type says otherwise, and arithmetic wraps. The
  one floating-point type is `f64` (chapter 2), software floating point on
  KlaussCPU.
- Examples print with `print`, which takes any number of values and adds no
  separators and no newline.

## The chapters

The guide is in [README.md](README.md). If you are in a hurry to blink LEDs,
read chapters 1, 2 and 17, then come back for the rest.
