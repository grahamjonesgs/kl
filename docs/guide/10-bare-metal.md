# 10. Bare metal

`--target klausscpu-none` builds a program that runs with no operating
system. It starts at the CPU's reset entry, owns every register, and can take
interrupts (chapter 11). The same source compiles for it, apart from the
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
  (its stack is the 64 KiB at the top of RAM, above the heap).
- **Start-up** shows its progress on the LEDs (`0x1111`, `0x2222`, `0x3333`,
  `0x4444`, then `0`) before `main` runs.
- **Every register is available**, not just the Linux whitelist, and every
  access is a plain `volatile` load or store.

```kl targets=x86,baremetal exit=101
fn main() {
    print("start\n");
    let a = [1, 2, 3];
    var i = 3;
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

## The UART directly

`print` is built on the `Uart` device, and you can use it yourself. The
transmitter takes one byte at a time, and **a byte written while it is busy is
lost**, so wait first:

```kl hw targets=x86,baremetal
use board;

fn putc(c: u8) {
    wait until !Uart.status.tx_busy;
    Uart.tx_data = c;
}

fn puts(s: str) {
    for c in s {
        if c == '\n' {
            putc('\r');
        }
        putc(c);
    }
}

fn main() {
    puts("byte by byte\n");
    for i in 0..3 {
        puts("tick ");
        putc('0' + i as u8);
        putc('\n');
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
above gives the *UART* output, which is what the emulator checks. Receiving is
`Uart.rx_data` (a `consuming` register) and `Uart.status.rx_empty`. Don't
mix your own UART output with `print`'s without care: both use the same
transmitter.

Under Linux the UART belongs to the kernel console, and the driver doesn't
allow it, so this program is for bare metal only. (`--target klausscpu-linux`
rejects `Uart` at compile time.)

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
