# 13. Talking to the hardware

The board's devices are memory-mapped: a device is a block of 64-bit
registers at fixed addresses, and reading or writing an address reads or
writes the device. In C you cast an address to a `volatile` pointer and hope
you got the width, the direction and the bit positions right. In Kl you
declare each register once, with its type and what it allows, and the
compiler checks every access.

## A first program

```kl hw targets=x86,linux,baremetal switches=0x00a5
use board;

fn main() {
    Board.leds = Board.switches;       // read one register, write another
    Rgb.led1.g = 9;                    // a 4-bit field: read, change, write
    Rgb.led1.r = 15;
    Seg7.all = 0x1234;                 // eight hex digits on the 7-segment display
    Board.leds ^= 0xFF;                // read, flip the low 8 bits, write back
    print("LEDs: ", Board.leds, ", red: ", Rgb.led1.r, "\n");
}
```
```text output
LEDs: 90, red: 15
```

`use board;` brings in the devices in `lib/board.kl`. A register is written
`Device.register`, a field `Device.register.field`. You read it by using it
as a value and write it by assigning to it. `Board.leds ^= 0xFF` and the
other `op=` forms work too.

On the PC this runs against a mock that logs every access. Here is the log of
the program above (`write` and `read` with the register's name, address and
value):

```text mmio
read  Board.switches @0xf0040008 -> 0xa5
write Board.leds @0xf0040000 = 0xa5
read  Rgb.led1 @0xf0020000 -> 0x0
write Rgb.led1 @0xf0020000 = 0x90
read  Rgb.led1 @0xf0020000 -> 0x90
write Rgb.led1 @0xf0020000 = 0xf90
write Seg7.all @0xf0030010 = 0x1234
read  Board.leds @0xf0040000 -> 0xa5
write Board.leds @0xf0040000 = 0x5a
read  Board.leds @0xf0040000 -> 0x5a
read  Rgb.led1 @0xf0020000 -> 0xf90
```

(That block is checked too, but it is attached to the program above and
only run on the PC. The same program on the klausscc emulator logs the
device-side view, which is what the board would show:)

```text io
LEDS 0x00a5
RGB1 0x090
RGB1 0xf90
SEG_ALL 00001234
LEDS 0x005a
```

Note the two reads of `Rgb.led1` when setting two fields: **a field write is a
read-modify-write**, two accesses. Keep that in mind when you share a register
with an interrupt handler or with something else that writes it.

## The board's devices

| Device | What | Registers (the common ones) |
|---|---|---|
| `Board` | 16 LEDs and 16 slide switches | `leds` (RW), `switches` (R; fields `sw0` to `sw15`) |
| `Seg7` | the eight-digit 7-segment display | `all` (8 hex digits), `low`, `high` (4 each), `blank` (trigger) |
| `Rgb` | two RGB LEDs | `led1`, `led2`: fields `r`, `g`, `b`, 4 bits each |
| `Uart` | the serial port | `tx_data`, `rx_data`, `status` (`tx_busy`, `rx_empty`, `rx_full`) |
| `Timer` | timers and the interrupt controller | `clock_ms`, `count`, `period`, `mask`, `pending`, `cpu_features` |
| `Cache`, `Perf` | cache controller, performance counters | counters, `info` |
| `Trng`, `Aes`, `Gcm`, `Blit`, `Vga` | random numbers, crypto, blitter, video | see `lib/board.kl` |

Read `lib/board.kl` for every register and field: it is the reference. It is
generated from the hardware's `MMIO_MAP.md`, so it follows the hardware.

Some details of the common ones:

- `Seg7.all` takes eight hex digits: each nibble of the value is one digit,
  so `0x1234` shows `1234` on the right-hand four. Write BCD (a nibble per
  decimal digit) to show decimal numbers. `Seg7.blank.trigger()` blanks it.
  The display *reads back* its raw, padded form, not what you wrote, so
  don't expect `Seg7.all` to read as `0x1234` on the real thing.
- `Rgb.led1` is 12 bits: `r` in bits 11..8, `g` in 7..4, `b` in 3..0. Each
  channel is 0 (off) to 15.
- `Timer.clock_ms` is a 64-bit read-only millisecond clock. It is the way to
  tell the time.

## Letters on the display: `use display;`

The hex registers can only show the digits 0 to F. A second register,
`Seg7.raw` (`SEG_RAW`, on bitstreams from seg7raw_release_8ad3039, which
set `Timer.cpu_features.seg_raw`), drives the segments directly: one byte per digit,
byte 0 the rightmost, bits 0 to 6 the segments a to g and bit 7 the decimal
point.

```text
 aaa
f   b
 ggg
e   c
 ddd  .dp
```

`use display;` brings in the display module (lib/display.kl, one of klc's
built-in libraries), which computes those patterns. Its items are written
`display.name` (chapter 10 is about modules). They are pure arithmetic, so
they work on every target, with or without `use board;`:

```kl
use display;

fn main() {
    // Text, left-aligned; a '.' lights the point of the digit before it.
    let t = display.text("12.5 C");
    print(display.digit(t, 6) == display.glyph('2') | display.SEG_DP, "\n");
    // Numbers, right-aligned, with blank leading digits.
    print(display.dec(-42) == display.text("     -42"), "\n");
    print(display.fixed(5, 2) == display.text("     0.05"), "\n");
    print(display.dec(123456789) == display.DASHES, "\n");    // too wide
    // Hex with a lower-case b and d, which aren't 8 and 0.
    print(display.hex(0xBD, 2) == display.text("      bd"), "\n");
    print(display.glyph('b') == display.SEG_C | display.SEG_D | display.SEG_E | display.SEG_F | display.SEG_G, "\n");
}
```
```text output
true
true
true
true
true
true
```

| Function | Gives |
|---|---|
| `display.text(s)` | `s` left-aligned; characters past the eighth digit are dropped |
| `display.dec(n)` | `n` right-aligned, `-` before a negative; all `-` if it doesn't fit |
| `display.fixed(n, places)` | the same with the point `places` digits from the right, zero-padded |
| `display.hex(n, digits)` | the low `digits` (1 to 8) hex digits |
| `display.glyph(c)` | the segments of one ASCII character (anything unknown is `-`) |
| `display.put(segs, i, g)`, `display.digit(segs, i)` | replace or read digit `i`, 0 the rightmost |
| `display.bcd(n)` | `n` (a u32) in binary-coded decimal, for the hex registers: 1234 is `0x1234` |

`display.SEG_A` to `display.SEG_G` and `display.SEG_DP` are the segment bits,
and `display.BLANK` and `display.DASHES` the all-blank and all-`-` patterns.
lib/display.kl lists every character's glyph. `use display.{text, dec};`
brings those two in so that they can be written without `display.`.

To show a pattern, write it to `Seg7.raw`. Check the feature bit first if
the program may meet an older bitstream, where the register reads 0 and
ignores writes:

```kl hw targets=x86,linux,baremetal mock="0xf00f0048=0x40000000"
use board;
use display;

fn main() {
    if Timer.cpu_features.seg_raw {
        Seg7.raw = display.text("HELLO");
        print("HELLO is up\n");
    } else {
        print("no Seg7.raw on this bitstream\n");
    }
}
```
```text output
HELLO is up
```

A write to `Seg7.all`, `Seg7.low`, `Seg7.high` or `Seg7.blank` goes back to
hex digits. examples/display_demo.kl shows text, numbers, decimal points, a
spinner and a count on the board.

For the hex registers, `display.bcd` turns a number into the decimal
digits they show:

```kl hw targets=x86,linux,baremetal
use board;
use display;

fn main() {
    let year: u32 = 2026;
    Seg7.all = display.bcd(year);           // shows 2026, not 7EA
    print(display.bcd(year) == 0x2026, "\n");
}
```
```text output
true
```

examples/display_art.kl draws patterns as ASCII art, to see them without the
board.

## Declaring a register

`lib/board.kl` is written in the same language you can use. A device looks
like this:

```kl hw targets=x86 mock="0xf0090000=0x41,0xf0090008=0x0,0xf0090008@3=0x1"
device Fifo at 0xF009_0000 {
    reg data   : R u8 @ 0x00 consuming;
    reg status : R u2 @ 0x08 { empty: bit 0, full: bit 1 }
    reg cmd    : W u8 @ 0x10 shadowed { go: bit 0, mode: bits 3..2, level: bits 7..4 }
    reg kick   : W   @ 0x18 trigger;
}

fn main() {
    Fifo.cmd.go = true;           // no read: the compiler keeps a copy of cmd
    Fifo.cmd.level = 5;
    Fifo.cmd.mode = 2;
    Fifo.kick.trigger();
    var n = 0;
    print("data:");
    while !Fifo.status.empty {    // each read of status is a register read
        print(" ", Fifo.data);    // each read of data pops a byte
        n += 1;
    }
    print("\n", n, " bytes\n");
}
```
```text output
data: 65 65 65
3 bytes
```
```text mmio
write Fifo.cmd @0xf0090010 = 0x1
write Fifo.cmd @0xf0090010 = 0x51
write Fifo.cmd @0xf0090010 = 0x59
write Fifo.kick @0xf0090018 = 0x0
read  Fifo.status @0xf0090008 -> 0x0
read  Fifo.data @0xf0090000 -> 0x41
read  Fifo.status @0xf0090008 -> 0x0
read  Fifo.data @0xf0090000 -> 0x41
read  Fifo.status @0xf0090008 -> 0x0
read  Fifo.data @0xf0090000 -> 0x41
read  Fifo.status @0xf0090008 -> 0x1
```

(The mock is a plain register file, so `data` reads 65 each time instead of
popping a FIFO, and the `mock=` setting makes `status` read 1 from its fourth
read on, which ends the loop.) The grammar is:

```kl fragment
device NAME at BASE {
    reg NAME : MODE [TYPE] @ OFFSET [ATTRIBUTES] [{ FIELDS }]
}
```

- `BASE` and each `OFFSET` are multiples of 8: registers are 64-bit
  doublewords, and every access is one 64-bit load or store of the whole
  register. (The compiler masks and shifts so that you see the register's
  declared width.)
- `MODE` is `R`, `W` or `RW`. The type is an integer type (`u16`, `i32`, ...) or
  `uN` for an N-bit register: `u12` is a `u16` value of which 12 bits are
  used. Values are cut to that width on write and read. When reads and writes
  differ, give both: the 7-segment display takes packed digits and reads back
  padded ones, `reg all : W u32, R u64 @ 0x10;`.
- **Fields**, in braces: `name: bit N` (a `bool`) or `name: bits HI..LO` (the
  smallest unsigned type that holds it), optionally followed by `as E` for a
  C-like enum whose values fit (`speed: bits 3..2 as Speed`). Fields can't
  overlap or leave the register.

### Attributes

| Attribute | Means |
|---|---|
| `consuming` | a read has a side effect (it pops a FIFO). The compiler won't read it for you |
| `trigger` | any write acts and the value doesn't matter: write it with `.trigger()` |
| `shadowed` | the compiler keeps a copy of the last value written (starting at 0), so a field write needn't read the register. It is for write-only registers |
| `linux` | the board's Linux driver allows it (next section) |
| `waitable` | the driver can wait for it to change in the kernel (chapter 15) |

## What the compiler checks

A field write on a readable register is a read-modify-write. On a write-only
register there is nothing to read, so you must either write the whole
register or declare it `shadowed`. These are all compile errors, each naming
the register.

Writing a read-only register, or reading a write-only one:

```kl fail hw
use board;

fn main() {
    Board.switches = 1;
    let x = Uart.tx_data;
}
```
```text error
error: `Board.switches` is read-only, so `Board.switches` can't be written
error: `Uart.tx_data` is write-only, so `Uart.tx_data` can't be read
```

Values too wide for a register or field, and the wrong type:

```kl fail hw
use board;

fn main() {
    Rgb.led1.r = 16;
    let small: u8 = 3;
    Board.leds = small;
}
```
```text error
error: 16 is too wide for the 4-bit field `Rgb.led1.r` (0..=15, 0xF)
error: mismatched types: expected u16, found u8
```

An unknown register or field (the message lists the right ones):

```kl fail hw
use board;

fn main() {
    Board.ledz = 1;
    let b = Uart.status.busy;
}
```
```text error
error: device `Board` has no register `ledz`
note: its registers are: leds, switches
error: register `Uart.status` has no field `busy`
note: its fields are: tx_busy, rx_empty, rx_full
```

Assigning to a trigger register with `=`:

```kl fail hw
use board;

fn main() {
    Seg7.blank = 1;
}
```
```text error
error: `Seg7.blank` is a trigger: any write acts and the value is ignored
note: write `Seg7.blank.trigger();`
```

The compiler also rejects a field write on a write-only register that isn't
`shadowed`, a field write on a `consuming` register (the read would have the
side effect), `op=` on a register whose reads and writes differ, and mistakes in
declarations: misaligned addresses, two registers at one offset, overlapping
fields, attributes that contradict the mode. The reference chapter lists the
messages.

### Warnings

klc also warns, and still builds the program. The first warning is a
`consuming` register read twice in one expression. Each read pops a byte, so
the order matters, and it is probably a mistake:

```kl hw targets=x86
device Fifo at 0xF009_0000 {
    reg data : R u16 @ 0x00 consuming;
}

fn main() {
    let word = Fifo.data << 8 | Fifo.data;
    print(word, "\n");
}
```
```text output
0
```
```text warning
warning: `Fifo.data` is read twice here, and each read has a side effect (it is `consuming`)
note: read it once into a variable: `let v = Fifo.data;`
```

## Waiting for a register

`wait until cond;` evaluates `cond` over and over until it is true:

```kl hw targets=x86,linux,baremetal
use board;

fn main() {
    let start = Timer.clock_ms;
    for n in 0..5 {
        Board.leds = 1 << n;
        wait until Timer.clock_ms - start >= (n as u64 + 1) * 20;
    }
    Board.leds = 0;
    print("done\n");
}
```
```text output
done
```

This is polling, so it uses the CPU. Chapter 15 has `wait change`, which asks
the kernel to sleep until a register changes.

## How accesses run

The source is the same everywhere. What happens when it runs is not.

**Bare metal** (`--target klausscpu-none`): a `volatile` 64-bit load or store
at the register's address, with the masking and shifting for fields around
it. Every register can be used.

**The board's Linux** (`klausscpu-linux`): user space can't map the device
registers on KlaussCPU, so each access is a call into the runtime, which
asks the kernel's `/dev/klausscpu-mmio` driver (an `ioctl`; a few
microseconds). The runtime opens the device the first time you use it. Three
consequences:

- **You must be root.** The driver is root-only.
- **Only some registers are allowed**: the LEDs and switches, the 7-segment
  display, the RGB LEDs, and the read-only `Timer.count`, `Timer.clock_ms` and
  `Timer.cpu_features`. `lib/board.kl` marks them `linux`. Using any other
  register in a `klausscpu-linux` program is a compile error:

```kl fail hw flags="--target klausscpu-linux"
use board;

fn main() {
    Uart.tx_data = 65;
}
```
```text error
error: `Uart.tx_data` (0xF0010000) can't be used in a klausscpu-linux program: Linux allows only the registers that /dev/klausscpu-mmio whitelists
note: the whitelisted registers are: Rgb.led1, Rgb.led2, Seg7.low, Seg7.high, Seg7.all, Seg7.blank, Seg7.raw, Seg7.mode, Board.leds, Board.switches, Timer.count, Timer.clock_ms, Timer.cpu_features
```

(The UART is the Linux console, and Linux owns the timers' interrupt
registers, so those are out of reach for good reason. The same program is fine
bare metal.)

- **A failed access panics**, naming the register: if the driver isn't
  there, or you aren't root, or the driver refuses the register. You can see
  the first on the PC with `--mmio linux`, which uses the Linux backend
  instead of the mock:

```kl hw targets=x86 flags="--mmio linux" exit=101
use board;

fn main() {
    print("before\n");
    Board.leds = 1;
    print("after\n");
}
```
```text output
before
```
```text stderr
can't write Board.leds (0xf0040000): there is no /dev/klausscpu-mmio (hardware access needs the board's Linux with the klausscpu-mmio driver)
```

On the board as root, you get `permission denied (hardware access needs
root)` if you forget `sudo`, or the driver's own refusal for a register it
doesn't know. A program's own `device` may mark any register `linux`, but the
driver still decides at run time: the kernel is the gate.

**The PC** (`x86_64-linux`): the mock. Registers are an in-memory file, all
zero at the start, and every access is logged, to stderr or to the file
named by `KL_MMIO_LOG`. `KL_MMIO_MOCK` sets initial values, as
`0xf0040008=0x1234` (the switches), and can change a register after it has
been read some number of times: `0xf0040008@3=0x5` makes it read `0x5` from its
fourth read on. That simulates someone flipping a switch. The mock is a
register file, nothing more: it doesn't model a FIFO or a clock. The two
exceptions are that each read of `Timer.clock_ms` or `Timer.count` adds 1
to it afterwards, so that time passes, and `wait change` (chapter 15).

## Exercises

1. Light LED `n` for `n` in `0..16`, one at a time, 100 ms each, then turn
   all off. *(Hint: `1 << n` needs the right type. `Board.leds` is a `u16`.)*
2. Make the 7-segment display show the number of switches that are on, in
   decimal. *(Hint: count bits in a loop; for a two-digit result use BCD,
   `tens << 4 | units`.)*
3. Declare a device of your own at `0xF009_0000` with a write-only control
   register with a field, and try to assign the field without `shadowed`.
   Read the error, and fix it both ways the note suggests.
