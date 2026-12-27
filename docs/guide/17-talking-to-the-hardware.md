# 17. Talking to the hardware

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
`display.name` (chapter 13 is about modules). They are pure arithmetic, so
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
| `display.float(x, places)` | an `f64` rounded to `places` decimals as `fmt.fixed` rounds it, shown as `fixed` shows it (`display.float(-3.14159, 2)` is `   -3.14`); all `-` for NaN, the infinities and what doesn't fit |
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

(The mock models only the board's own devices, so this one's registers are
plain: `data` reads 65 each time instead of popping a FIFO, and the `mock=`
setting makes `status` read 1 from its fourth read on, which ends the
loop.) The grammar is:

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
| `waitable` | the driver can wait for it to change in the kernel (chapter 19) |

After the attributes a register may have a **rule**, `when COND`, which says
when it is ready:

```kl hw targets=x86
device Link at 0xF009_0000 {
    reg data   : W u8 @ 0x00 when !status.busy;
    reg got    : R u8 @ 0x08 consuming when !status.empty;
    reg status : R u8 @ 0x10 { busy: bit 0, empty: bit 1 }
    reg speed  : RW u16 @ 0x18 when !status.busy keeps;
}

fn main() {
    wait Link.speed = 300;
    wait Link.data = 'K';
    let answer = wait Link.got within 5 ms else { 0 };
    print(answer, "\n");
}
```
```text output
0
```

The rule is about writes, or about reads if the register can't be written.
The compiler refuses an access where the program hasn't just looked, and `wait`
waits until the register is ready (both below, "Until it is ready"). A rule is made of tests of the same device's
registers, named without the device:

| Test | True when |
|---|---|
| `status.ready`, `!status.busy` | a one-bit field is 1, or 0 |
| `state == 2`, `status.level == 3` | a register or a field has this value |
| `status & 0x30 == 0x10` | these bits have this value |
| `status & 4 != 0` | this bit is 1 |

`&&` and `||` join tests. A rule can't test a `consuming` register, since
looking at it would change it.

`keeps` says that a write needs the condition but doesn't end it. Writing
`speed` starts nothing, so the link is still ready afterwards; writing `data`
makes it busy.

The board's rules are in `lib/board.kl`: for the UART, the random number
generator, the blitter, AES and GCM, and the second-level cache's control
register.

### Several devices of one kind

The board has two RGB LEDs with the same register. A **device type** declares the
registers once, and each device says its type and its address:

```kl hw targets=x86
device type Led {
    reg color : RW u12 @ 0x00 linux { r: bits 11..8, g: bits 7..4, b: bits 3..0 }
}

device Left: Led at 0xF002_0000;
device Right: Led at 0xF002_0008;

impl Led {
    fn red(self) {
        self.color = 0xF00;
    }
}

fn blue(led: Led, level: u8) {
    led.color.b = level;
}

fn main() {
    let leds = [Left, Right];
    for led in leds {
        led.red();
    }
    blue(Right, 7);
    print(Left.color, " ", Right.color, " ", leds[0] == Left, "\n");
}
```
```text output
3840 3847 true
```

Such a device is a value. You can pass it to a function, keep it in a variable, a
struct or an array, and compare it. The value is only the address, 8 bytes, and
copying it doesn't touch the device. A function is compiled once and works for each
device of the type.

`Left.color` works as with any other device. The type can have methods, like a
struct, and `pub device type` lets other modules use it.

A few rules:

- You can't make a device in the program; you declare it, with its address. So `take`
  and `alloc`, which make a zero value, don't accept one, and it has no `Drop`.
- A method can't have the name of a register.
- A register of a device type can't be `shadowed`.
- An interrupt belongs to one device, not to the type:
  `device A: T at ADDR { interrupt done = 1; }`.
- A device declared without a type, such as `Uart`, isn't a value.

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

## Waiting for a time

`wait 20 ms;` lets 20 milliseconds pass, `wait 2 s;` two seconds. It needs
no library and works on the PC, under Linux and on bare metal:

```kl hw targets=x86,linux,baremetal
use board;

fn main() {
    var pause = 1;
    for led in 0..4 {
        Board.leds = 1 << led;
        wait pause ms;
        pause *= 2;
    }
    wait pause / 2 ms;
    print("done\n");
}
```
```text output
done
```

The time is any integer expression, without parentheses too. At least that
long passes, never less, and 0 or a negative number doesn't wait. The
program sleeps if it can: under Linux always, on bare metal with the
CPU's `DELAY`, or `WAIT` while a timer interrupt is coming, and the last
bit is spent looking at the cycle counter. So on bare metal it is right to
a few microseconds. Interrupt and `every` handlers (chapter 19) run
meanwhile. In a handler itself, and in `critical`, the wait is an error,
since the whole program would stand still.

There is no `wait 50 us;`. An operating system can't sleep that exactly. On
bare metal watch the cycle counter, which counts 100 a microsecond:

```kl hw targets=baremetal
use cpu;

fn main() {
    let start = cpu.cycle();
    wait until cpu.cycle() - start >= 100 * 50;
    print(cpu.cycle() - start < 100 * 60, "\n");
}
```
```text output
true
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

### Until it is ready: `wait` and a register

A device that is busy loses what you write to it, and one with nothing to give
gives an old value. The device itself doesn't tell you. The UART takes one byte
at a time, and sending one takes 3.3 µs, so the second byte of this program would
be lost. The compiler refuses it:

```kl fail hw
use board;

fn main() {
    wait until !Uart.status.tx_busy;
    Uart.tx_data = 'a';
    Uart.tx_data = 'b';
}
```
```text error
error: `Uart.tx_data` can be written only when `!status.tx_busy`, and that check is used up
note: this write of `Uart.tx_data` used it up
note: a write before that is lost
help: wait for it: `wait Uart.tx_data = 'b'`
```

`lib/board.kl` says when the register is ready
(`reg tx_data : W u8 @ 0x00 when !status.tx_busy;`), and `wait` before the
write waits for that:

```kl hw targets=x86,baremetal
use board;

fn main() {
    for c in "ab\r\n" {
        wait Uart.tx_data = c;
    }
}
```
```text uart
ab
```

| Form | Does |
|---|---|
| `wait Uart.tx_data = b;` | works out `b`, waits until the register is ready, writes |
| `let b = wait Uart.rx_data;` | waits until the register is ready, reads |
| `wait Uart.rx_data within 5 ms` | the same for at most 5 ms: an `Option`, `None` when the time is up |
| `wait Uart.rx_data within 5 ms else { 0 }` | the same, with a value (or a `return`, a `break`...) instead of `None` |

The unit is `ms` or `s`. `within 0 ms` looks once. A write has no `within`.

A plain write or read is fine where the program has just looked, on every way
to that line:

```kl hw targets=x86
use board;

fn typed() -> Option<u8> {
    if Uart.status.rx_empty {
        return None;
    }
    Some(Uart.rx_data)
}

fn main() {
    wait until !Uart.status.tx_busy;
    Uart.tx_data = 'a';
    print(typed(), "\n");
}
```
```text output
aNone
```

A look at a copy counts too (`let s = Uart.status;`, then `if s & 1 == 0`), and so does a
condition kept in a variable (`let free = !Uart.status.tx_busy;`), as long as nothing in
between may have used the device. A mask can be a constant with a name.

What ends a check:

- a write of the register (not with `keeps`), or a read that takes something
  away (`consuming`);
- a call of a function that may do that, or of any C function;
- `print`, for the UART: on the board text goes out there too;
- a handler that may use the device. The check then counts only if it is in one
  `critical` with the access (chapter 19). `wait REG` does that itself: it
  looks and writes with interrupts off, and looks again if a handler came
  first. Interrupts are off only for that moment, not while it waits.

The check must be in the same function, and in a form klc understands: a field, or
bits compared with `==` or `!=`, in a condition or a `match`. If your program knows better, say
because the blitter's interrupt told it that the copy is done, write
`Blit.ctrl.unchecked(1);`, or `Uart.rx_data.unchecked()` for a read. That is the
plain access, and nobody looks.

The compiler can't see everything. A write to another register can make a device
busy too, such as `Trng.ctrl.reseed`, and a pointer to a device's address is out of
its sight.

With a device type, a look counts for the one device you looked at, and klc knows
that device by where it is: a variable, a field such as `self.port`, or what a pointer
points to:

```kl fail hw
device type Port {
    reg data   : W u8 @ 0x00 when !status.busy;
    reg status : R u8 @ 0x10 { busy: bit 0, }
}

device A0: Port at 0xF00A_0000;
device A1: Port at 0xF00B_0000;

fn send(p: Port, q: Port) {
    wait until !p.status.busy;
    q.data = 1;
}

fn main() {
    send(A0, A1);
}
```
```text error
error: `Port.data` can be written only when `!status.busy`, and what was checked may be another device
note: checked here
note: a write before that is lost
note: klc knows a device by where it is: a variable, a field of one, or what a pointer points to; not an element of an array. A device is another one once that place may have been set. One is remembered at a time: check right before the write
help: check it right before the write, with the device in a variable: `let p = ...;`
```

For a device in an array, put it in a variable first: `let p = ALL[i];`, then
`wait p.data = 1`. klc remembers one look at a time, so look at one device, use it, and
then look at the next. A write through any value of the type ends the check, because two
variables may hold the same device. So does anything that may put another device in the
place, such as a call of a method that can change `self`.

A handler and `critical` may use `wait REG` too, but everything else stands
still until the device is ready. That is 3.3 µs for a byte sent, but for a
byte received it is until someone types one.

If the device never gets ready, `wait REG` never ends, as `wait until`.

This is polling, so it uses the CPU. Chapter 19 has `wait change`, which asks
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
    wait Uart.tx_data = 65;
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
fourth read on. That simulates someone flipping a switch.

The registers programs wait on behave as the board's do (the klausscc
emulator's models are the reference), unless `KL_MMIO_MOCK` names them, which
makes them plain registers again:

| Device | What the mock does |
|---|---|
| time | every access takes 100 cycles of mock time (1 µs on the board), and so does each byte `print` writes to the busy UART (below); `Timer.clock_ms` is the mock time's milliseconds once the program has used the UART's registers, and before that (as before these devices existed) each read gives its value, then adds 1 and is a millisecond of mock time, so a delay loop's log stays short |
| `Timer.count`, `Timer.period`, `Timer.pending` | the period starts as the board's, `0xfffff` (about 10.5 ms); the count runs with mock time from the last `period` write; when it passes the period it starts again from 0 and sets `pending.timer`, which stays set (the mock runs no `interrupt` handlers); `count` and `pending` ignore writes |
| `Uart.tx_data`, `Uart.status.tx_busy` | a byte written goes to standard output (on bare metal everything goes to the UART), and the transmitter is busy for 334 cycles; a byte written while it is busy is lost, and logged as `drop`. Standard output is the UART's on bare metal, so `print` waits for the transmitter and leaves it busy too: `print(...)` and then `Uart.tx_data = b` loses `b` on the mock as on the board |
| `Uart.rx_data`, `Uart.status.rx_empty`, `rx_full` | what `KL_MMIO_MOCK`'s `uart=4b6c` typed (two hex digits a byte; several `uart=` type one after another) arrives a byte every 2000 cycles of mock time while the FIFO has room, as klausscc types `--uart-in`; `rx_data` pops one (0 when the FIFO is empty), `rx_empty` says it is, `rx_full` that it holds 16. A script that names `rx_data` (`0xf0010008@0=0x41`) keeps `status` plain too |
| `Cache.status`, `Cache.info`, ... | no cache walk ever runs; the geometry is the board's |
| `use cpu;` (below) | a file of system registers, `Sr.CYCLE` the mock time; `wait` runs the time to the timer's next expiry (and stops the program when the timer can't interrupt: `Timer.mask.timer` or `Timer.vec0` is 0 and no `every` runs), `delay` by its cycles |

The mock is a model, not an emulator: it doesn't run `interrupt` handlers, `Sr.STATUS`
reads what was last written (not the interrupt bit `critical` clears), a
typed byte comes after 2000 cycles of mock time where klausscc counts 2000
instructions, and `ICACHE_INFO` and `L2_INFO` are the current board's
(klausscc's are an older bitstream's).

`wait change` (chapter 19) samples the register as the driver does.

A `test fn` can work the mock itself, with a clock that handlers follow too:
`use mock;` (chapter 15).

## Memory layout

A device often reads memory, not only registers: the blitter's source, the
SD card's sectors, a descriptor a DMA engine follows. Such memory must be laid
out byte for byte as the device expects, aligned as it needs, and kept
coherent with the CPU's data cache. Kl's tools for that are Rust's.

### Sizes and offsets

`size_of(T)`, `align_of(T)` and `offset_of(T, field)` are compile-time
integers: the layout klc gives a type, the same on every target. Like
`alloc(T)`, they take a type. Their value takes the integer type the
context wants, as a literal does, so they fit in constants and array
lengths:

```kl
struct Sample { t: u32, value: i16, ok: bool }

let SAMPLES = 16;
var log: [SAMPLES * size_of(Sample)]u8 = [0; SAMPLES * size_of(Sample)];

fn main() {
    print(size_of(Sample), " ", align_of(Sample), " ", offset_of(Sample, ok), "\n");
    print(log.len, " ", size_of((u8, u64)), " ", size_of([3]u16), "\n");
}
```
```text output
8 4 6
128 16 6
```

A struct has C's layout (chapter 16): each field at the next offset its
type's alignment allows, the struct's size a multiple of its largest
alignment. An `f64` is 8 bytes, 8-aligned, as C's `double` (a packed
struct may hold one at any offset). (A struct's own field types can't use `size_of`: layouts are worked
out after the field types.) Like `alloc`, the three names are built in: a
function of the program can't be called `size_of`, `align_of` or
`offset_of` (one written before they existed must be renamed), though a
local variable or a method may be.

### Packed structs

`#[repr(packed)]` drops the padding: each field right after the one before,
the struct 1-aligned. It is how a protocol header or a record in a file is
laid out (`#[repr(C, packed)]` is the same thing, written as in Rust, since
every Kl struct is `repr(C)` already):

```kl hw targets=x86,linux,baremetal
#[repr(C, packed)]
struct Header {
    kind: u8,
    len: u32,
    crc: u16,
}

fn main() {
    var h = Header { kind: 1, len: 1000, crc: 0xBEEF };
    h.len += 24;
    print(size_of(Header), " ", offset_of(Header, crc), " ", h, "\n");
}
```
```text output
7 5 Header { kind: 1, len: 1024, crc: 48879 }
```

`h.len` is at offset 1, so on KlaussCPU it is misaligned, and a 32-bit store
to a misaligned address traps. Kl reads and writes such a field with byte
accesses where it must, so reading, assigning and `op=` all work. What it
refuses, as Rust does, is a pointer or slice to it: a `*u32` promises a
4-aligned address.

```kl fail hw
#[repr(packed)]
struct Header {
    kind: u8,
    len: u32,
}

fn bump(n: *u32) {
    *n += 1;
}

fn main() {
    var h = Header { kind: 1, len: 2 };
    bump(&h.len);
}
```
```text error
error: can't point to this u32: it is in the field `len` of the packed struct `Header`, which may be misaligned
help: copy it into a local first (`let v = x.len;`), and write it back with an assignment
```

A packed struct holds plain data only: integers, bools, C-like enums, raw
pointers, function values, and arrays and structs of those (no owners,
views or tagged unions).

`#[repr(packed(N))]` (N a power of two) packs less tightly, as C's
`#pragma pack(N)`: each field is aligned to its own alignment or N,
whichever is smaller, and the struct to its largest field's alignment or
N. `packed(1)` is `packed`. A field aligned to N or less is aligned
wherever the struct is, so a pointer to it is fine; one aligned beyond N
may be misaligned, and is treated as a packed struct's fields are:

```kl hw targets=x86,linux,baremetal
#[repr(packed(4))]
struct Record {
    kind: u8,
    count: u32,
    stamp: u64,
}

fn bump(n: *u32) {
    *n += 1;
}

fn main() {
    var r = Record { kind: 1, count: 2, stamp: 3 };
    bump(&r.count);     // 4-aligned: fine
    r.stamp += 1;       // at offset 8, but only 4-aligned: byte-wise
    print(size_of(Record), " ", align_of(Record), " ", offset_of(Record, stamp), " ", r, "\n");
}
```
```text output
16 4 8 Record { kind: 1, count: 3, stamp: 4 }
```

`&r.stamp` would be refused, as `&h.len` is above.

### Aligned structs and variables

`#[repr(align(N))]` makes a struct at least N-aligned (N a power of two up to
65536), and its size a multiple of N. Every variable of the type, a local or
a top-level one or an element of an array, is then N-aligned: a DMA
descriptor, a cache line of its own. `#[align(N)]` aligns one top-level
variable, and `#[unsafe(link_section = ".name")]` puts it in an ELF section
of that name (for a linker script, or a debugger). As in Rust 2024, the
section is an unsafe attribute, written inside `unsafe(...)`: the section
decides what the linker and the loader do with the variable, which Kl's
checks can't see. Even so, klc refuses the sections the toolchain gives a
meaning to (`.init_array`, `.fini_array`, `.ctors`, `.init`, `.text`,
`.tdata`, `.got`, `.plt`, `.eh_frame`, `.dynamic`, `.interp`, `.debug`
and others, with any suffix): the C runtime would call a word in
`.init_array` as a function before `main`. A variable in a zero-filled
section (`.bss`, `.sbss`, `.bss.name`) must start as zero.

```kl hw targets=x86,linux,baremetal
#[repr(align(32))]
struct Desc {
    addr: u32,
    len: u16,
    flags: u16,
}

#[unsafe(link_section = ".kl_dma")]
#[align(512)]
var SECTOR: [512]u8 = [0; 512];

var RING: [4]Desc = [Desc { addr: 0, len: 0, flags: 0 }; 4];

fn main() {
    print(size_of(Desc), " ", &RING[1] as u64 % 32, " ", &SECTOR as u64 % 512, "\n");
}
```
```text output
32 0 0
```

`p as u64` is a pointer's address, and `a as *raw T` a raw pointer from an
address (following it needs `unsafe`): what a device's address register
takes. The heap gives an aligned type its alignment too: `alloc(Desc)`,
`alloc([]Desc, n)` and a `[dyn]Desc` (as it grows) are 32-aligned, through
the C library's `posix_memalign` where the type is aligned beyond the 8
bytes its `malloc` gives. Kl has no way to put a variable at a fixed
address: on bare metal the program, its heap and its stack share all of
DDR, so nothing there is free to give away; `0x0700_0000 as *raw T` reaches
memory at an address you know is free.

## The CPU's own instructions: `use cpu;`

Some things are instructions, not registers: the system registers (MFSR,
MTSR), the cycle counter, WAIT, DCBZ. `use cpu;` (lib/cpu.kl) gives them as
functions, intrinsics that klc turns into the instruction itself. The cache
operations are the cache controller's registers, wrapped as the kernel does
it (one walk at a time, a range covering its partial first line):

| Function | What | Bare metal | Linux | `unsafe` |
|---|---|---|---|---|
| `cpu.mfsr(cpu.Sr.X)` | read a system register | all | `STATUS`, `TP`, `CYCLE` | |
| `cpu.mtsr(cpu.Sr.X, v)` | write one (not `CYCLE`) | all | no | yes |
| `cpu.cycle()` | the cycle counter | yes | yes | |
| `cpu.wait()`, `cpu.delay(n)` | WAIT, DELAYR (n × 8192 cycles) | yes | no | |
| `cpu.fence()` | a memory fence | yes | yes | |
| `cpu.dcache_flush()`, `dcache_invalidate()`, `icache_invalidate()` | the whole cache | yes | no | |
| `cpu.dcache_clean_range(a, n)`, `dcache_invalidate_range(a, n)`, `icache_invalidate_range(a, n)` | the lines of n bytes from address a | yes | no | |
| `cpu.dcbz(a)` | zero the 32-byte line holding a | yes | yes | yes |
| `cpu.tlbwi()`, `tlbr()`, `tlbp()`, `tlbinv()` | the TLB's instructions | yes | no | yes |
| `cpu.syscall(n, a0, ..., a5)` | a Linux system call | no | yes | yes |

The register is a constant (`cpu.Sr.EVEC`): it is part of the instruction.
A safe call can still stop the CPU: `cpu.mfsr` of a register the bitstream
lacks (an MPU or TLB register on a build without them) is an illegal
instruction, and `cpu.wait()` with no interrupt unmasked and vectored
sleeps for good (the PC's mock stops the program there). `cpu.delay(n)`
counts only n's low 32 bits.
Under Linux the program runs in user mode, and an intrinsic that needs
supervisor mode is a compile error:

```kl fail hw flags="--target klausscpu-linux"
use cpu;

fn main() {
    print(cpu.cycle(), "\n");          // fine: user mode reads CYCLE
    let v = cpu.mfsr(cpu.Sr.EVEC);
}
```
```text error
error: `cpu.mfsr(Sr.EVEC)` needs supervisor mode, and a klausscpu-linux program runs in user mode
note: user mode may read only `Sr.STATUS`, `Sr.TP` and `Sr.CYCLE`
```

Timing a piece of code works everywhere:

```kl hw targets=x86,linux,baremetal
use cpu;

fn main() {
    let start = cpu.cycle();
    var sum = 0;
    for i in 0..1000 {
        sum += i;
    }
    let took = cpu.cycle() - start;
    print(sum, ", took cycles: ", took > 0, "\n");
}
```
```text output
499500, took cycles: true
```

A DMA transfer needs the cache around it: before a device reads a buffer the
CPU wrote, clean it; after a device wrote one, invalidate it before reading.
Bare metal only (under Linux the kernel does this for its drivers):

```kl hw targets=x86,baremetal mock="0xf00f0048=0x8000000"
use cpu;

#[align(32)]
var BUF: [64]u8 = [0; 64];

fn main() {
    for i in 0..64 {
        BUF[i] = i as u8;
    }
    let at = &BUF as u64;
    cpu.dcache_clean_range(at, 64);        // the device may read BUF now
    // ... start the device, wait for it ...
    cpu.dcache_invalidate_range(at, 64);   // then read what it wrote
    print(BUF[63], "\n");
}
```
```text output
63
```

On the PC the mock logs each one as the register accesses bare metal makes
(here with the range operations, `CPU_FEATURES[27]`, which the `mock=`
setting turns on; without them a range is the whole cache, as on an older
bitstream). The system registers and the cycle counter are the mock's own.

The TLB's instructions work on the registers `Sr.TLB_HI`, `Sr.TLB_LO` and
`Sr.TLB_INDEX` (CPU_ARCHITECTURE.md §13.4): `tlbwi` writes entry
`TLB_INDEX` from the other two, `tlbr` reads it back into them, `tlbp`
looks `TLB_HI`'s page and address space up (setting `TLB_INDEX` to the
entry, or its bit 31 on a miss), and `tlbinv` clears every entry. They are
bare metal's, `unsafe` (with translation on, an entry decides what memory
an address reaches), and on the PC the mock's TLB of 32 entries (whose
registers, as the CPU's, keep only their bits: `mfsr` after `mtsr` of
0xFFFF_FFFF to `Sr.TLB_INDEX` reads 0x8000_001F):

```kl hw targets=x86,baremetal
use cpu;

fn main() {
    unsafe {
        cpu.mtsr(cpu.Sr.TLB_HI, 0x0042_0005);  // page 0x42, address space 5
        cpu.mtsr(cpu.Sr.TLB_LO, 0x0010_0007);  // frame 0x10, read, write, valid
        cpu.mtsr(cpu.Sr.TLB_INDEX, 3);
        cpu.tlbwi();
        cpu.mtsr(cpu.Sr.TLB_INDEX, 0);
        cpu.tlbp();                            // look page 0x42 up again
    }
    print("found at ", cpu.mfsr(cpu.Sr.TLB_INDEX), "\n");
}
```
```text output
found at 3
```

`cpu.syscall(n, a0, a1, a2, a3, a4, a5)` is a system call under the
board's Linux: klausscpu's ABI (the number in r12, the arguments in r0 to
r5), Linux's generic numbers (`write` 64, `getpid` 172), and the kernel's
result, a negative errno on failure, as the raw system call gives it. Pass
0 for the arguments a call doesn't take. It's `unsafe`: the kernel follows
the pointers you pass. Kl's buffered output is written out first, so
output stays in order. On the PC the mock makes `read`, `write`, `getpid`
and `gettid` the PC's own system calls and gives -38 (ENOSYS, what Linux
gives for a number it lacks) for the rest, logging each; on bare metal,
which has no kernel, it's a compile error.

```kl hw targets=x86,linux
use cpu;

fn main() {
    let msg: [6]u8 = [104, 101, 108, 108, 111, 10];   // "hello\n"
    let n = unsafe { cpu.syscall(64, 1, &msg as u64, 6, 0, 0, 0) };
    print("wrote ", n, "\n");
}
```
```text output
hello
wrote 6
```

## Exercises

1. Light LED `n` for `n` in `0..16`, one at a time, 100 ms each, then turn
   all off. *(Hint: `1 << n` needs the right type. `Board.leds` is a `u16`.)*
2. Make the 7-segment display show the number of switches that are on, in
   decimal. *(Hint: count bits in a loop; for a two-digit result use BCD,
   `tens << 4 | units`.)*
3. Declare a device of your own at `0xF009_0000` with a write-only control
   register with a field, and try to assign the field without `shadowed`.
   Read the error, and fix it both ways the note suggests.
4. Lay out an Ethernet header as a packed struct (two 6-byte addresses and
   a `u16` type) and check its size with `size_of`. Then try `&h.ty` and
   read the error.
5. Time `print` with `cpu.cycle()`: how many cycles does printing one
   number take on the emulator?
