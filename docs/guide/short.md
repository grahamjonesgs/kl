# Kl in an afternoon

Kl is a small programming language for the KlaussCPU board. It looks a lot
like Rust, but you don't need to know Rust. If you can write a loop and a
function in any language, you can read this.

You don't need the board either. Almost everything here runs on an ordinary
PC, where klc pretends to be the hardware.

The order is hardware first. You light LEDs, read switches and count button
presses. Then comes just enough of the language to understand those programs.
The [full guide](README.md) has the rest.

1. [A first program](#1-a-first-program)
2. [LEDs and switches](#2-leds-and-switches)
3. [Doing something every so often](#3-doing-something-every-so-often)
4. [Sharing data with a handler](#4-sharing-data-with-a-handler)
5. [Events](#5-events)
6. [A project: a press counter](#6-a-project-a-press-counter)
7. [Four places to run it](#7-four-places-to-run-it)
8. [Enough of the language](#8-enough-of-the-language)
9. [Testing](#9-testing)
10. [Your editor, and what to read next](#10-your-editor-and-what-to-read-next)

## 1. A first program

The compiler is called `klc`. Build it once, from a copy of the Kl
repository. You need `clang`, `xz` and `python3`:

```sh
bootstrap/build.sh     # makes build/klc (and build/klc-tools beside it)
```

[Chapter 1](01-getting-started.md) says more about this, and about putting
`klc` on your PATH.

Save this as `hello.kl`:

```kl
fn main() {
    print("hello from Kl\n");
}
```
```text output
hello from Kl
```

Then run it:

```sh
klc run hello.kl
```

`fn main()` is where a program starts. `print` writes whatever you give it.
It adds no newline, so you write `\n` yourself. Statements end with `;`, and
`{ }` groups them.

`klc run` compiles the program and runs it straight away, on the machine you
are sitting at. When something is wrong, klc says where and doesn't build:

```kl fail
fn main() {
    let count = 1;
    count = 2;
}
```
```text error
cannot assign to `count`, which is not declared with `var`
```

(`let` makes a name that never changes. Use `var` for one that does.)

## 2. LEDs and switches

The board has 16 LEDs above 16 slide switches, an eight-digit display made of
seven-segment digits, and two colour LEDs.

A program talks to these through **registers**. A register is a numbered
place in the machine that is wired to a device. Writing it does something.
Reading it asks the device a question. In Kl every register has a name. Save
this as `leds.kl`:

```kl switches=0x00a5
use board;

fn main() {
    Board.leds = Board.switches;       // the LEDs copy the switches
    print("the switches read ", Board.switches, "\n");
}
```
```text output
the switches read 165
```

`use board;` brings in the names. `Board.switches` holds 16 bits, one for
each switch. `Board.leds` holds 16 bits, one for each LED. Here the switches
are set to `0x00a5`, which is 165. (`0x` starts a number written in base 16,
called hex. It is handy, because each hex digit is exactly four switches.)

### Where is the hardware on a PC?

On a PC the registers are pretend ones, called the **mock**. They start at
zero. The mock also keeps a log: a line for every read and write, so you can
see what your program did. The log goes to the error output, along with any
error messages. Here is the log of the program above:

```text mmio
read  Board.switches @0xf0040008 -> 0xa5
write Board.leds @0xf0040000 = 0xa5
read  Board.switches @0xf0040008 -> 0xa5
```

The log is noisy in a program that reads often. Send it somewhere else with
`KL_MMIO_LOG`:

```sh
KL_MMIO_LOG=log.txt klc run leds.kl     # or /dev/null to throw it away
```

You can set the pretend switches with another environment variable. The long
number is the address of the switch register:

```sh
KL_MMIO_MOCK=0xf0040008=0x1234 klc run leds.kl
```

### Bits

To look at one switch, use its name, `sw0` to `sw15`. It is a `bool`: true or
false. To set LEDs, build the number bit by bit. `1 << 3` means "a 1, moved
three places left", which is the fourth LED (counting starts at 0):

```kl switches=0x0001
use board;

fn main() {
    if Board.switches.sw0 {
        Board.leds = 1 << 3 | 1 << 0;      // LEDs 3 and 0
    } else {
        Board.leds = 0;
    }
    Board.leds ^= 0x00ff;                  // flip the low eight LEDs
    print("LEDs: ", Board.leds, "\n");
}
```
```text output
LEDs: 246
```

`|` joins bits, `&` picks bits out and `^` flips them.

### The other devices

```kl
use board;

fn main() {
    Seg7.all = 0x2026;      // the display shows 2026
    Rgb.led1.r = 15;        // colour LED 1: full red (0 to 15)
    Rgb.led1.g = 4;         // ...and a little green
    print("done\n");
}
```
```text output
done
```

The display shows hex digits. To show an ordinary decimal number, convert it
first with `display.bcd`, from `use display;`. You will see that in the
project below.

### Mistakes klc catches

The compiler knows what each register allows. You can't write to the
switches:

```kl fail
use board;

fn main() {
    Board.switches = 1;
}
```
```text error
`Board.switches` is read-only
```

Nor can you put a number that doesn't fit into a small field:

```kl fail
use board;

fn main() {
    Rgb.led1.r = 16;
}
```
```text error
16 is too wide for the 4-bit field `Rgb.led1.r`
```

### A device that is busy

Some devices need time. The serial port, `Uart`, sends one byte at a time. A
byte written while it is still busy is lost, and the device doesn't say so.
klc knows which registers are like that, and refuses:

```kl fail hw
use board;

fn main() {
    Uart.tx_data = 'h';
    Uart.tx_data = 'i';
}
```
```text error
`Uart.tx_data` can be written only when `!status.tx_busy`
help: wait for it: `wait Uart.tx_data = 'h'`
```

Put `wait` in front, and the program waits until the device is ready, then
writes:

```kl hw targets=x86,baremetal
use board;

fn main() {
    wait Uart.tx_data = 'h';
    wait Uart.tx_data = 'i';
    wait Uart.tx_data = '\n';
}
```
```text uart
hi
```

Reading works the same way: `let b = wait Uart.rx_data;` waits for a byte to
arrive. The LEDs, switches and displays are always ready, so they need no
`wait`. (This program is for the PC and for bare metal. Under Linux the serial
port belongs to Linux.)

## 3. Doing something every so often

To blink an LED, you need to do something on a beat. Kl has `every`:

```kl
use board;

shared var blinks: u32 = 0;

every 100 ms {
    Board.leds ^= 1;      // flip LED 0
    blinks += 1;
}

fn main() {
    wait until blinks >= 6;
    print("blinked six times\n");
}
```
```text output
blinked six times
```

The block after `every 100 ms` is called a **handler**. It runs ten times a
second, on its own, whatever `main` is doing. You can write several handlers
with different times. You can give seconds too: `every 2 s`.

`main` does the waiting. `wait until` pauses until the condition is true.
When `main` returns, the program ends and the handlers stop with it.

Handlers should be quick, and should not wait: nothing else gets on while one
runs. klc also stops them using memory that has to be asked for and given
back (growing strings and lists). `print` is fine.

### Several jobs: tasks

A handler is good for something short. For a job with several steps and waits
in between, write a **task**. Each task is written as if it were the only one,
and `run` starts them together:

```kl targets=x86,linux,baremetal
use board;

var flips = 0;

task blink {
    for _ in 0..6 {          // six times
        Board.leds ^= 1;
        flips += 1;
        wait 10 ms;
    }
}

task report {
    print("watching\n");
    wait until flips == 6;
    print("six flips\n");
}

fn main() {
    run blink, report;
    print("both have ended\n");
}
```
```text output
watching
six flips
both have ended
```

`wait 10 ms;` lets that much time pass. Tasks take turns, and only at a `wait`:
one runs until it has to wait, then another goes on. So nothing changes
`flips` while `blink` is in the middle of `flips += 1`. But a task that never
waits keeps all the others from running.

Tasks work on the PC and on the board, with and without Linux, but not yet on
a Mac. [Chapter 19](19-interrupts-and-time.md#tasks-several-things-in-turn)
has the rest.

## 4. Sharing data with a handler

The handler can run at any moment, even halfway through something `main` is
doing. So data that both use needs care.

First, say that it is shared. `shared var` tells klc that someone else may
change it at any moment, so it must really read and write memory each time.
If you forget, klc tells you:

```kl fail
var count: u32 = 0;

every 10 ms {
    count += 1;
}

fn main() {
    wait until count > 3;
}
```
```text error
`count` is used by the `every` handler and used by the main program, so it must be `shared`
```

A variable that only the handler uses needs no `shared`.

### Lost updates

`count += 1` looks like one step. It is really three: read `count`, add one,
write it back. Suppose the handler runs between the read and the write, and
adds one too. `main` then writes its old number plus one, and the handler's
addition vanishes. This is a **lost update**. It happens rarely, so it is
very hard to find by testing. klc refuses to compile it:

```kl fail
shared var count: u32 = 0;

every 10 ms {
    count += 1;
}

fn main() {
    count += 1;
    print(count, "\n");
}
```
```text error
`count += 1` can lose an update: the `every` handler writes `count` too
help: use the atomic operation: `count.fetch_add(1);`
```

There are two cures.

- An **atomic operation** such as `count.fetch_add(1)` does all three steps
  as one. Nothing can get in between.
- `critical { ... }` holds the handlers off while its block runs. Use it when
  several things must change, or be read, together. Keep it short.

```kl
shared var count: u32 = 0;

every 10 ms {
    count += 1;
}

fn main() {
    count.fetch_add(1000);
    wait until count >= 1005;
    critical {
        count = count - 1000;
    }
    let now = critical { count };
    print("nothing lost: ", now >= 5, "\n");
}
```
```text output
nothing lost: true
```

A handler needs neither cure, because no other handler can interrupt it.

klc checks each statement on its own. It can't see a mistake spread over two
statements, such as `let c = count; count = c + 1;`. Put those in one
`critical`. [Chapter 19](19-interrupts-and-time.md) lists the cases klc
misses.

## 5. Events

Often a handler has news for `main`: a button was pressed, a byte arrived. A
shared variable holds only the latest value, so news can be missed. A
**queue** keeps every item, in order:

```kl
shared queue ticks: [8]u32;      // room for 8 numbers

var n: u32 = 0;                  // only the handler uses this

every 10 ms {
    if n < 3 {
        n += 1;
        ticks.push(n * 100);
    }
}

fn main() {
    for _ in 0..3 {
        let t = wait ticks;      // the oldest one, waiting if need be
        print("got ", t, "\n");
    }
    print("lost: ", ticks.lost, "\n");
}
```
```text output
got 100
got 200
got 300
lost: 0
```

- `push` adds an item. If the queue is full it is dropped, and counted in
  `lost`.
- `wait ticks` takes the oldest item. It pauses until there is one.
- `for _ in 0..3` repeats three times. `0..3` means 0, 1 and 2, and `_` says
  we don't need the number.

To stop waiting after a while, add a time limit and say what to do then:

```kl
shared queue keys: [8]u8;

var sent = false;

every 10 ms {
    if !sent {
        keys.push(7);
        sent = true;
    }
}

fn main() {
    loop {
        let k = wait keys within 200 ms else { break };
        print("key ", k, "\n");
    }
    print("all quiet\n");
}
```
```text output
key 7
all quiet
```

`loop` repeats for ever, and `break` leaves it.

## 6. A project: a press counter

Now a real program. Count how often a button is pressed, show the count on
the display, and let a second button reset it.

The board support in Kl doesn't name the push buttons, so we use switches as
buttons. Switch 0 counts, and switch 15 resets. Flick it up and down again
for one "press".

### Step 1: the obvious way

Look at the switch every millisecond. When it has just gone from off to on,
count one. `&&` means "and", and `!` means "not".

```kl mock="0xf0040008=0x0,0xf0040008@5=0x1,0xf0040008@6=0x0,0xf0040008@7=0x1,0xf0040008@8=0x0,0xf0040008@9=0x1,0xf0040008@25=0x0"
use board;

shared var ticks: u32 = 0;
shared var presses: u32 = 0;

var was_on = false;      // only the handler uses this

every 1 ms {
    let on = Board.switches.sw0;
    if on && !was_on {
        presses += 1;
    }
    was_on = on;
    ticks += 1;
}

fn main() {
    wait until ticks >= 40;
    print("presses counted: ", presses, "\n");
}
```
```text output
presses counted: 3
```

That was **one** press. A mechanical switch bounces: its contact chatters on
and off for a few milliseconds before it settles. On the PC the mock can play
that part. This is how the run above was started:

```sh
KL_MMIO_MOCK=0xf0040008=0x0,0xf0040008@5=0x1,0xf0040008@6=0x0,0xf0040008@7=0x1,0xf0040008@8=0x0,0xf0040008@9=0x1,0xf0040008@25=0x0 klc run naive.kl
```

`0xf0040008@5=0x1` means "after 5 reads, the switches read 1". So this flips
the switch on, off, on, off, on, and then off much later.

### Step 2: wait for it to settle

The cure is called **debouncing**: believe a change only when the switch has
read the same new value several times in a row.

We need this for two switches, so we put what each one remembers into a
**struct**: a group of named values. Then we give it a function of its own, a
**method**. `var self` means the method may change the struct it was called
on.

Each press goes into a queue as an **enum**: a type whose value is one of a
few named choices, here `Up` or `Reset`. `match` picks the code for each.

```kl mock="0xf0040008=0x0,0xf0040008@5=0x1,0xf0040008@6=0x0,0xf0040008@7=0x1,0xf0040008@20=0x0,0xf0040008@30=0x1,0xf0040008@40=0x0,0xf0040008@50=0x8000,0xf0040008@60=0x0"
use board;
use display;

/// Readings in a row (1 ms apart) before a change is believed.
let STABLE: u8 = 5;

struct Button {
    mask: u16,      // which switch: one bit
    down: bool,     // what we believe it is
    run: u8,        // readings in a row that disagree
}

impl Button {
    /// Takes one reading of all the switches. True when this button has
    /// just been pressed, after any bouncing has stopped.
    fn pressed(var self, switches: u16) -> bool {
        let raw = switches & self.mask != 0;
        if raw == self.down {
            self.run = 0;
            return false;
        }
        self.run += 1;
        if self.run < STABLE {
            return false;
        }
        self.down = raw;
        self.run = 0;
        raw
    }
}

enum Event { Up, Reset }

var up = Button { mask: 0x0001, down: false, run: 0 };
var reset = Button { mask: 0x8000, down: false, run: 0 };

shared queue events: [8]Event;

every 1 ms {
    let now = Board.switches;
    if up.pressed(now) {
        events.push(Event.Up);
    }
    if reset.pressed(now) {
        events.push(Event.Reset);
    }
}

fn main() {
    var count: u32 = 0;
    Seg7.all = display.bcd(count);
    loop {
        let e = wait events within 3 s else { break };
        match e {
            Event.Up => count += 1,
            Event.Reset => count = 0,
        }
        Seg7.all = display.bcd(count);
        print("count: ", count, "\n");
    }
    print("quiet: stopping at ", count, "\n");
}
```
```text output
count: 1
count: 2
count: 0
quiet: stopping at 0
```

This time the mock bounces the first press, presses once more and then
presses reset:

```sh
KL_MMIO_MOCK=0xf0040008=0x0,0xf0040008@5=0x1,0xf0040008@6=0x0,0xf0040008@7=0x1,0xf0040008@20=0x0,0xf0040008@30=0x1,0xf0040008@40=0x0,0xf0040008@50=0x8000,0xf0040008@60=0x0 klc run counter.kl
```

The count is right.

Read it from the bottom up. `main` owns the count and the display. The
handler only watches the switches and reports presses. The queue carries the
news between them, so no shared variable and no `critical` is needed. The
program stops after three quiet seconds. Without that, it would run for ever.

`display.bcd(count)` turns 12 into `0x12`, so that the display shows "12"
and not "C".

## 7. Four places to run it

The same file runs in four places. Call it `counter.kl`.

**On your PC**, with the mock (throwing the long log away):

```sh
KL_MMIO_LOG=/dev/null klc run counter.kl
```

With the switches at rest, this waits three seconds and prints `quiet:
stopping at 0`.

**In the emulator.** `klausscc` is the board's loader program. It also has a
pretend KlaussCPU that runs the real machine code. First build for **bare
metal**, which means with no operating system, then run it:

```sh
klc build counter.kl --target klausscpu-none -o counter.elf
klausscc -i counter.elf --emulate --switches 0x0001
```

Switch 0 is on from the start, so it counts one press:

```kl targets=baremetal switches=0x0001
use board;
use display;

let STABLE: u8 = 5;

struct Button { mask: u16, down: bool, run: u8 }

impl Button {
    fn pressed(var self, switches: u16) -> bool {
        let raw = switches & self.mask != 0;
        if raw == self.down {
            self.run = 0;
            return false;
        }
        self.run += 1;
        if self.run < STABLE {
            return false;
        }
        self.down = raw;
        self.run = 0;
        raw
    }
}

enum Event { Up, Reset }

var up = Button { mask: 0x0001, down: false, run: 0 };
var reset = Button { mask: 0x8000, down: false, run: 0 };

shared queue events: [8]Event;

every 1 ms {
    let now = Board.switches;
    if up.pressed(now) {
        events.push(Event.Up);
    }
    if reset.pressed(now) {
        events.push(Event.Reset);
    }
}

fn main() {
    var count: u32 = 0;
    Seg7.all = display.bcd(count);
    loop {
        let e = wait events within 3 s else { break };
        match e {
            Event.Up => count += 1,
            Event.Reset => count = 0,
        }
        Seg7.all = display.bcd(count);
        print("count: ", count, "\n");
    }
    print("quiet: stopping at ", count, "\n");
}
```
```text uart
count: 1
quiet: stopping at 1
```

(That is the same program as step 2 with the comments left out.) Waiting
costs the emulator almost nothing: it skips the three quiet seconds, so this
ends at once.

**On the board, under Linux.** Build for the default target, copy it over and
run it as `root`, because only root may touch the registers:

```sh
klc build counter.kl -o counter
scp counter root@board:/data/
ssh root@board /data/counter
```

`board` stands for your board's address. klc is on the board too, so you can
also edit and `klc run` there.

**On the board, bare metal.** Send the file over the USB serial cable and
watch what it prints:

```sh
klausscc -i counter.elf -s -m
```

This **replaces Linux until the next boot**. Your program now has the whole
board.

A Mac works like the PC, with the mock, except that it has no tasks yet.

The differences between Linux and bare metal are small for programs like these.
Under Linux only the LEDs, switches, displays, colour LEDs and clock can be
used. Bare metal has every register.

## 8. Enough of the language

You have seen most of it already. Here are the pieces in order.

### Values

`let` names a value that stays. `var` names one that can change. klc usually
works out the type. The whole-number types say how many bits they have and
whether they can be negative: `u8`, `u16`, `u32`, `u64` (never negative) and
`i8`, `i16`, `i32`, `i64`. A plain number takes the type the place wants, or
`i64` if nothing says. `bool` is `true` or
`false`, and `f64` is a number with a decimal point.

Types are never mixed by accident. Convert with `as`. Arithmetic that
overflows wraps round, as on the hardware:

```kl
fn main() {
    let small: u8 = 250;
    var total: i64 = 1000;
    total += small as i64;
    print(total, " ", small + 10, "\n");
}
```
```text output
1250 4
```

### Functions

Parameters have types. So does the result, after `->`. The last expression of
a block is its value, so no `return` is needed. `if` also has a value:

```kl
fn bigger(a: i64, b: i64) -> i64 {
    if a > b { a } else { b }
}

fn main() {
    var best = 0;
    for x in [3, 9, 4] {
        best = bigger(best, x);
    }
    print(best, "\n");
}
```
```text output
9
```

### Structs, enums and match

A struct groups values. `impl` gives it functions. `self` reads the value,
and `var self` may change it. An enum is one of several choices, and a choice
may carry data. `match` must cover every choice, so adding one later makes
klc show you where to handle it:

```kl
enum Shape {
    Circle(i64),          // the radius
    Box(i64, i64),        // width and height
}

fn area(s: Shape) -> i64 {
    match s {
        Shape.Circle(r) => 3 * r * r,
        Shape.Box(w, h) => w * h,
    }
}

fn main() {
    print(area(Shape.Circle(10)), " ", area(Shape.Box(4, 5)), "\n");
    print(Shape.Box(1, 2), "\n");
}
```
```text output
300 20
Shape.Box(1, 2)
```

### When there may be no answer

A value that may be missing is an
`Option`: either `Some(x)` or `None`. A call that may fail gives a `Result`:
either `Ok(x)` or `Err(why)`. You must deal with both before you can use `x`.

A `?` after a value means: if it is `None` or an `Err`, leave this function
now and give that back. Otherwise carry on with what is inside.

```kl
use text;

enum Problem { NoNumber, TooBig }

fn percent(s: str) -> Result<i64, Problem> {
    let Ok(n) = text.parse_int(s) else { return Err(Problem.NoNumber); };
    if n > 100 {
        return Err(Problem.TooBig);
    }
    Ok(n)
}

fn double(s: str) -> Result<i64, Problem> {
    let n = percent(s)?;
    Ok(n * 2)
}

fn first_even(xs: []const i64) -> Option<i64> {
    for x in xs {
        if x % 2 == 0 {
            return Some(x);
        }
    }
    None
}

fn main() {
    for s in ["40", "400", "forty"] {
        match double(s) {
            Ok(n) => print(s, " doubled is ", n, "\n"),
            Err(e) => print(s, ": ", e, "\n"),
        }
    }
    if let Some(x) = first_even([3, 8, 9][..]) {
        print("first even: ", x, "\n");
    }
}
```
```text output
40 doubled is 80
400: TooBig
forty: NoNumber
first even: 8
```

`if let` runs its block only if the value has that shape. `let ... else` is the
other way round: it takes the value out, or runs the `else` block, which must
leave.

### Arrays and strings

`[4]u8` is an array of exactly four bytes. `[dyn]i64` is a list that can
grow, and `String` is text that can grow. Fixed text in quotes is a `str`.
Using an index outside an array stops the program with a message:

```kl
fn main() {
    let fixed: [3]u8 = [10, 20, 30];
    var list: [dyn]i64 = [];
    for x in fixed {
        list.push(x as i64 * 2);
    }
    var name: String = [];
    append(&name, "Kl");
    append(&name, " ", list.len, " items");
    print(name, ": ", list, "\n");
    print(fixed[1], "\n");
}
```
```text output
Kl 3 items: [20, 40, 60]
20
```

(`&name` lends `name` to `append`, so that it can add to it.)

### Owners and views

Growing data lives in memory that must be given back at some point. In Kl
exactly one name **owns** it. When that name goes out of scope, the memory is
freed. There is nothing to remember and no garbage collector.

Giving the value to someone else **moves** it. The old name is then empty,
and klc won't let you use it:

```kl fail
fn main() {
    var a: String = [];
    append(&a, "hello");
    let b = a;
    print(a, "\n");
}
```
```text error
`a` is used here after it was moved
```

Most of the time you don't want to give a value away. You want to let a
function look. That is a **view**: `[]const u8` is a view of some bytes, and
`*String` points at a String so that it can be changed. `[..]` makes a view of
the whole of something:

```kl
fn total(xs: []const i64) -> i64 {
    var sum = 0;
    for x in xs {
        sum += x;
    }
    sum
}

fn add_greeting(s: *String) {
    append(s, "hello");
}

fn main() {
    var list: [dyn]i64 = [];
    for n in 1..=3 {
        list.push(n);                 // 1, 2 and 3
    }
    print(total(list[..]), "\n");     // lent for reading
    var msg: String = [];
    add_greeting(&msg);               // lent for changing
    print(msg, " ", list.len, "\n");  // both are still ours
}
```
```text output
6
hello 3
```

klc also checks that a view is not used after the thing it looks at has
changed or gone. Its messages say which line lent the view. That is the whole
idea. [Chapter 6](06-ownership-and-borrowing.md) is the long version.

## 9. Testing

A function marked `test fn` is a test. It does its work with `assert_eq(left,
right)`, which stops and shows both sides if they differ. Run all the tests in
a file with `klc test`. They need no board: the `Button` of section 6 is
plain logic, so you can feed it readings by hand. Put the struct and its
tests in a file of their own. Here `STABLE` is 3, to keep the lists short:

```kl test=button.kl
let STABLE: u8 = 3;

struct Button { mask: u16, down: bool, run: u8 }

impl Button {
    fn pressed(var self, switches: u16) -> bool {
        let raw = switches & self.mask != 0;
        if raw == self.down {
            self.run = 0;
            return false;
        }
        self.run += 1;
        if self.run < STABLE {
            return false;
        }
        self.down = raw;
        self.run = 0;
        raw
    }
}

fn presses(readings: []const i64) -> i64 {
    var b = Button { mask: 1, down: false, run: 0 };
    var n = 0;
    for r in readings {
        if b.pressed(r as u16) {
            n += 1;
        }
    }
    n
}

test fn a_clean_press_counts_once() {
    assert_eq(presses([0, 1, 1, 1, 1, 1, 0, 0, 0][..]), 1);
}

test fn bouncing_counts_once() {
    assert_eq(presses([0, 1, 0, 1, 0, 1, 1, 1, 1][..]), 1);
}

test fn a_short_glitch_counts_nothing() {
    assert_eq(presses([0, 1, 1, 0, 0, 0][..]), 0);
}
```

`klc test button.kl` says:

```text output
ok    a_clean_press_counts_once
ok    bouncing_counts_once
ok    a_short_glitch_counts_nothing
3 passed, 0 failed
```

A failing test says which line failed and what both values were. Each test
runs by itself, so one crash doesn't stop the rest.

### Testing with the pretend board

A test can also work the mock itself: flip a switch, let time pass, and look at
what the program wrote. That is what `use mock;` is for. Here the light blinks
only while switch 0 is up:

```kl test=blinker.kl
use board;
use mock;

every 100 ms {
    if Board.switches.sw0 {
        Board.leds ^= 1;
    }
}

fn main() {
    loop {
        wait 1 s;
    }
}

test fn blinks_only_while_the_switch_is_up() {
    mock.start(main);
    mock.run_for(1 s);
    assert_eq(mock.writes(Board.leds).len, 0);
    mock.set(Board.switches.sw0, true);
    mock.run_for(1 s);
    assert_eq(mock.writes(Board.leds).len, 10);
}
```
```text output
ok    blinks_only_while_the_switch_is_up
1 passed, 0 failed
```

- `mock.start(main)` starts the program. It moves only while the test lets
  time pass.
- `mock.run_for(1 s)` lets one second pass. It is the mock's own time, so
  the test doesn't take a second, and it gives the same result every time.
- `mock.set` sets what the program reads. `mock.writes` lists everything it
  wrote to a register. `mock.last` gives the latest value as an `Option`, since
  there may be none: `assert_eq(mock.last(Board.leds), Some(3));`.

These tests run on a PC or a Mac.
[Chapter 15](15-testing.md#testing-a-program-that-uses-the-board-use-mock)
has the rest, such as `mock.after`, which can play a bouncing switch.

## 10. Your editor, and what to read next

The `editors` folder of the Kl repository has an extension for VS Code and
colouring for Vim. To install the VS Code one:

```sh
editors/install-vscode.sh
```

It shows errors as you type, tells you what a register is when you hover over
it, formats your code, runs tests, and lets you step through a program in the
debugger. `klc fmt file.kl` formats a file from the command line.
[Chapter 22](22-editing-and-debugging.md) has the details.

The [full guide](README.md), when you want more:

- [Talking to the hardware](17-talking-to-the-hardware.md): every device,
  and how to describe your own.
- [Interrupts and time](19-interrupts-and-time.md): queues, `critical`,
  atomic operations, tasks, and `wait change` to sleep until a switch moves.
- [Bare metal](18-bare-metal.md): the serial port and the emulator.
- [A worked project](20-a-worked-project.md): a reaction-time game.
- [Structs, arrays and strings](05-structs-arrays-slices-strings.md) and
  [Option and Result](09-option-and-result.md).
- [Testing](15-testing.md) and [the reference](21-reference.md).

The programs in [`examples/`](../../examples) are good to read, too.
