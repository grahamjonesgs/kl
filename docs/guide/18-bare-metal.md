# 18. Bare metal

`--target klausscpu-none` builds a program that runs with no operating
system. It starts at the CPU's reset entry, owns every register, and can take
interrupts (chapter 19). The same source compiles for it, apart from the
things only Linux has.

```kl hw targets=x86,baremetal
use board;

fn main() {
    print("hello from bare metal\n");
    Board.leds = 0xF00F;
}
```
```text output
hello from bare metal
```

Build it and run it on the emulator:

```sh
klc build hello.kl --target klausscpu-none -o hello.elf
klausscc -i hello.elf --emulate
```

`klausscc` is the assembler and emulator from the `klausscc` repository,
the board's tool for loading programs. `--emulate` runs the program on a
model of the CPU and the board's devices, and prints the UART output:

```text
--- Emulator finished: 28011 instructions, stop = Halt ---
--- Captured UART output ---
hello from bare metal
--- end UART ---
```

KlaussCPU has no FPU: an `f64` program (chapter 2) calls compiler-rt's
soft-float routines, which klc links from the KlaussCPU toolchain
(klausscpu-runtime's `build-builtins.sh` builds them), and picolibc's libm
for `sin` and friends.

Add `--board-io-log FILE` to log every write to the LEDs, 7-segment display
and RGB LEDs, and `--switches 0x00a5` to set the switches. The tests for
this guide use both. `--max-instructions N` stops a runaway program (the
default is 50 million).

## On the board

```sh
klausscc -i hello.elf -s -m
```

This sends the ELF over the board's USB serial port (`-s`) and then watches
the UART (`-m`). **It replaces Linux on the board until the next boot**: the
board is now running your program, and the UART is its console. Linux is back
after the next boot.

## What `main` gets

- **`print` writes to the UART**, with `\n` going out as CR LF. Since
  interrupts exist, the runtime sends each byte itself, waiting for the
  transmitter and storing the byte with interrupts off, so a handler that
  prints can't corrupt the main program's output.
- **A panic prints its message on the UART and halts**, like returning from
  `main` does. The status of `main` (or 101 for a panic) is left in register
  `r12`, where a debugger can read it.
- **The heap** is the C library's `malloc` over the RAM after the program.
  `--leak-check` reports at the end, as on Linux, and `--checked` works too
  (its stack is the 64 KiB at the top of RAM, above the heap). Owners are
  dropped here as anywhere (chapter 6); a panic or `os.exit` drops nothing.
  A `[dyn]` that grows doubles its room, so while it grows it can hold up to
  twice what it ends with: `reserve(n)` first, then `push` or `extend`
  (chapter 19).
- **The stack is small**, and a drop that recurses uses it. A list (one
  `box` of its own type) is dropped in a loop, however long, but a tree is
  dropped by recursion, a frame for each level, so its depth is the tree's
  height: a deep, unbalanced tree can overflow the stack. Keep trees
  shallow here, or take a deep one apart yourself in a loop with `take`.
- **Start-up** shows its progress on the LEDs (`0x1111`, `0x2222`, `0x3333`,
  `0x4444`, then `0`) before `main` runs.
- **Every register is available**, not just the Linux whitelist, and every
  access is a plain `volatile` load or store.

```kl targets=x86,baremetal exit=101
fn main() {
    print("start\n");
    let a = [1, 2, 3];
    let i = 3;
    print(a[i], "\n");
    print("not reached\n");
}
```
```text output
start
```
```text stderr
index out of bounds: the len is 3 but the index is 3
```

On bare metal the panic message appears on the UART, after the program's own
output. The test checks that the UART starts with the expected output and
contains the message.

## The UART directly: `use uart;`

`print` is built on the `Uart` device. To read what is typed, or to write
single bytes, use the `uart` module (lib/uart.kl, one of klc's libraries;
chapter 13). The transmitter takes one byte at a time, and **a byte written
while it is busy is lost**, so its functions wait first, with `wait
Uart.tx_data = b;` (chapter 17). They may be used in the main program and in a
handler (chapter 19) at the same time:

```kl hw targets=x86,baremetal
use uart;

fn main() {
    uart.puts("byte by byte\n");       // '\n' goes out as "\r\n"
    for i in 0..3 {
        uart.puts("tick ");
        uart.putc('0' + i as u8);
        uart.putc('\n');
    }
}
```
```text uart
byte by byte
tick 0
tick 1
tick 2
```

On the PC this program prints nothing (the mock has no UART), so the block
above gives the *UART* output, which is what the emulator checks.

| Function | Does |
|---|---|
| `uart.putc(c)`, `uart.puts(s)` | send a byte, a str; `'\n'` goes as `"\r\n"` |
| `uart.write_byte(b)` | send a byte as it is |
| `uart.getc() -> u8` | the next byte received, waiting for one |
| `uart.try_getc() -> Option<u8>` | `Some(b)` if a byte has come, else `None` at once |
| `uart.ready() -> bool` | whether a byte has come |
| `uart.read_line(&line)` | a line typed at a terminal, into a String: echoed, Backspace and DEL erase, Ctrl-U erases the line, Enter (CR, LF or CR LF) ends it |

A command shell is a loop around `read_line` (the tests type into the
emulator's UART, as you would at a terminal):

```kl hw targets=baremetal uart-in="hello\rquit\r"
use uart;

fn main() {
    var line: String = [];
    loop {
        uart.puts("> ");
        uart.read_line(&line);
        if line == "quit" {
            break;
        }
        print("you said: ", line, "\n");
    }
}
```
```text uart
> hello
you said: hello
> quit
```

Don't mix your own UART output with `print`'s within a line without care:
both use the same transmitter, a byte at a time.

Under Linux the UART belongs to the kernel console, and the driver doesn't
allow it, so the `uart` module's functions are for bare metal only: with
`--target klausscpu-linux`, a call of one is an error that says so.

## What is different under Linux

| | Linux | Bare metal |
|---|---|---|
| Registers | the whitelist only | all of them |
| `print` | stdout | the UART |
| Exit | the status is the process's | halts; status in `r12` |
| Interrupts | `every N ms` (a timer signal) | `interrupt` handlers, `every N ms` |
| Heap | `malloc` | `malloc` over the free RAM |
| Files, network | whatever Linux gives | none |

Pick bare metal when you want exact timing, interrupts, or the registers
Linux owns. Pick Linux for everything else: the whole board is available, you
can log in to it, and a mistake doesn't need a power cycle.

## Exercises

1. Build the hello program and run it on the emulator. Then change the LED
   value and look at the `--board-io-log` file. What are the first five
   lines?
2. Write a bare-metal program that reads `Board.switches` and writes it to
   `Board.leds` ten times, printing the value each time. Set the switches
   with `--switches`.
3. Trigger a panic with a null pointer instead of an index. What does the
   UART show, and what is the last thing on the LEDs?
