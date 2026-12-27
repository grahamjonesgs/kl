# 19. Interrupts and time

Many hardware programs have two threads of control: the main program, and
something that happens on its own, such as a timer tick. Kl has a few tools
for that, and they differ between Linux and bare metal, because the two
operating environments own different things. This chapter says what is portable
and what is not.

| | Linux | Bare metal |
|---|---|---|
| `every N ms { }` | yes (a timer signal) | yes (the timer interrupt) |
| `shared var`, `critical { }` | yes | yes |
| `interrupt Dev.source { }` | **no** (compile error) | yes |
| `wait change` | yes (the kernel sleeps) | yes (it polls the clock) |

## every: periodic work, everywhere

```kl hw targets=x86,linux,baremetal
use board;

shared var count: u32 = 0;

every 100 ms {
    if count < 5 {
        count += 1;
        Seg7.all = count;
    }
}

fn main() {
    wait until count == 5;
    print("counted to ", count, "\n");
    let now = critical { count };
    print("read with interrupts off: ", now, "\n");
}
```
```text output
counted to 5
read with interrupts off: 5
```

`every N ms { ... }` (or `N s`) at the top level runs its body about every N
milliseconds, from the program's start until it ends. N is from 1 to 42949
ms. The first run comes within N ms of the start. A program may have
several (below).

- On **bare metal** it is the timer interrupt: before `main`, the start-up
  code sets the timer's period, installs the handler and unmasks the source.
- Under **Linux** it is a timer signal, `SIGALRM` (from `setitimer` for one
  `every`, from a POSIX timer for several), and the body runs in the
  signal handler. That preempts the main program wherever it is, just like an
  interrupt. The body doesn't nest: `SIGALRM` is blocked while it runs.
  It always runs on the program's own thread, also when linked C code has
  threads of its own.

Either way, the body preempts `main` at any point, so **`main` and the body
must be careful with shared data**. The language gives you the pieces.

### Several `every` handlers

A program may have any number of `every` handlers, with different periods.
Each runs every period of its own, the first time a period after the
start, from one dispatcher that shares the one timer among them:

- Under **Linux** the dispatcher (in the runtime) keeps each handler's
  next deadline on the monotonic clock and sets a one-shot timer for the
  earliest. When it fires, the handlers that are due run, and the timer
  is set again for the next deadline. So the program is woken only when a
  handler is due: with `every 10 ms` and `every 15 ms`, at 10, 15, 20, 30,
  40, 45 ms...
- On **bare metal** the board's one timer ticks at the greatest common
  divisor of the periods, and on each tick a dispatcher the compiler writes
  counts every handler's ticks and runs each handler whose period is up.
  With `every 10 ms` and `every 15 ms` the timer ticks every 5 ms. (The
  timer has only a period, and writing it restarts the count, so setting
  it for each next deadline would drift by the time each write takes.)

Either way the handlers run at the same times, in the same order:

```kl targets=linux,baremetal
shared var log: [8]u8 = [0; 8];
shared var n: i64 = 0;

fn note(c: u8) {
    if n < 8 {
        log[n] = c;
        n += 1;
    }
}

every 10 ms { note('A'); }

every 15 ms { note('B'); }

fn main() {
    wait until n == 8;
    let seen = critical { log };
    print(seen[..] as str, "\n");
}
```
```text output
ABAABABA
```

- **Order**: when several are due at once (at 30 ms above, both), they
  run one after the other, in the order they are declared in the file.
- **No handler interrupts another**: the dispatcher runs them all from one
  timer interrupt or signal, with interrupts off on bare metal and
  `SIGALRM` blocked under Linux. So two handlers may share a variable
  without `critical`; only the main program needs `shared` and `critical`
  against them, as with one.
- **Time**: handlers due together run back to back, so together they
  should take less than the time to the next deadline (bare metal: the
  tick). Otherwise the next run is late, and runs missed beyond it are
  lost, not made up: a pending interrupt (bare metal) or signal (Linux) is
  remembered only once, and under Linux a handler whose deadline passed
  more than a period ago runs once and then keeps to its schedule. Nothing
  drifts: each deadline is the previous one plus the period, not "now plus
  the period", so a late run doesn't move the ones after it, and the
  handlers keep in step with each other. (Under Linux, a late wake-up that
  finds several handlers due runs them in the order of their deadlines.)
- **Cost**: under Linux each wake-up is a signal: a trip into the kernel,
  a signal frame and a return from it, and a `wait until` wakes to look
  again, an estimated 15 to 30 µs on the board. The program is woken only
  when a handler is due, so `every 7 ms` and `every 11 ms` cost about 220
  signals a second (the runs of both, less the times they coincide), as
  the two would separately. On bare metal the timer ticks even when no
  handler is due, so a short tick (the gcd of 7 ms and 10 ms is 1 ms)
  costs an interrupt and a few instructions per handler a thousand times a
  second; periods with a larger common divisor (10 ms and 15 ms tick every
  5 ms) tick less often.

## Events: a shared queue

Most handlers have something to tell the main program: a key was pressed, a
byte arrived. A `shared queue` carries such events, in order, and `wait`
takes the oldest, asleep until there is one:

```kl hw targets=x86,linux,baremetal
struct Event { key: u8, down: bool }

shared queue events: [8]Event;      // room for 8, empty at the start

var step: u8 = 0;                   // the handler's own

every 5 ms {
    if step < 4 {
        events.push(Event { key: step / 2, down: step % 2 == 0 });
        step += 1;
    }
}

fn main() {
    for _ in 0..4 {
        let e = wait events;
        print("key ", e.key, if e.down { " down" } else { " up" }, "\n");
    }
    print(events.len, " waiting, ", events.lost, " lost\n");
}
```
```text output
key 0 down
key 0 up
key 1 down
key 1 up
0 waiting, 0 lost
```

| | gives | |
|---|---|---|
| `q.push(e)` | `bool` | adds `e` at the end; `false` if the queue is full |
| `q.pop()` | `Option<T>` | the oldest, or `None`; doesn't wait |
| `wait q` | `T` | the oldest, as soon as there is one |
| `wait q within N ms` (or `s`) | `Option<T>` | the same, or `None` when the time is up |
| `wait q within N ms else { ... }` | `T` | the same; the block runs when the time is up, and leaves or gives a `T` |
| `q.len` | `i64` | how many are in it |
| `q.lost` | `u32` | how many `push`es found it full since the start (it wraps) |

- **A full queue drops the new event** and counts it in `lost`: a handler
  can't wait for room. What is in the queue stays, in order. To keep the
  newest instead, make room in the handler:
  `if !q.push(e) { q.pop(); q.push(e); }`. (`lost` goes up by one then too:
  the event taken out is lost.)
- **Both sides may push and pop**, in as many places as you like. For a
  device that sends, `main` pushes and the handler pops.
- **Each `push` and `pop` is whole**: outside a handler it runs in `critical`
  by itself, so you need none. Two of them, or `if q.len > 0 { q.pop() }`,
  are two steps, and a handler can come in between.
- **What it holds** is what a `shared` variable may (below): numbers,
  `bool`s, enums, and structs, tuples and arrays of those. The length is a
  constant, 1 to 65536, and the queue takes no initial value.
- **The queue isn't a value**: it can't be copied, printed, indexed or
  pointed to. These forms are all there is. A `pub shared queue` of
  module `rx` is `rx.events.pop()` and `wait rx.events`.
- **`wait q` is an error where it could never end**: in a handler, in
  `critical`, and in a program where no handler pushes to `q`. So is
  `wait q within ...` there: it could only time out.
- **`within` never gives up early**: at least that time passes, by the clock
  that `Timer.clock_ms` shows on bare metal. `within 0 ms` only looks. The
  program sleeps meanwhile; on bare metal the last timer tick before the
  end is spent looking at the clock, and so is the whole time if the timer
  is masked.

`within` makes "until nothing has happened for a while" one line:

```kl hw targets=x86,linux,baremetal
shared queue keys: [8]u8;

var ticks: u32 = 0;

every 5 ms {
    ticks += 1;
    if ticks <= 3 { keys.push(ticks as u8); }
}

fn main() {
    loop {
        let k = wait keys within 300 ms else { break };
        print("key ", k, "\n");
    }
    print("quiet\n");
}
```
```text output
key 1
key 2
key 3
quiet
```

examples/debounce.kl reads bouncing switches this way.

## shared and critical

A variable that both the main program and a handler use, with one of them
writing it, must be declared `shared`. Otherwise the compiler may keep it in
a register on either side, and neither would see the other's writes:

```kl fail hw
use board;

var count: u32 = 0;

every 10 ms {
    count += 1;
}

fn main() {
    wait until count > 3;
}
```
```text error
error: `count` is used by the `every` handler and used by the main program, so it must be `shared`
note: declare it `shared var count`, so that every access reads or writes memory
```

A `shared var` lives in memory for both sides: each read sees the other
side's last write. A variable only the handler uses (a private
`var`) needn't be shared.

- A shared variable holds integers, `f64`s, `bool`s and enums, or structs,
  tuples and fixed arrays of them. It can't hold a String, a `box`, a
  `[dyn]`, a view, a function or anything with a `Drop`. A number, `bool` or
  plain enum is read or written whole by one load or store; a struct isn't,
  so it has a rule of its own ("Shared structs", below).
- It can be pointed to (`&ticks`), sliced, or lent to a method only where no
  handler can come in: in `critical` or in a handler. Elsewhere, copy it
  into a local.
- `shared let` is an error (a `let` never changes).
- Each element of a shared array is accessed on its own. A whole-array copy
  could see a handler's update half done, so it must be in `critical`
  ("Updates and whole arrays", below).

`critical { ... }` runs its block with interrupts off (under Linux, with
`SIGALRM` blocked) and restores the previous state however it is left: the
end of the block, `return`, `break` or `continue`. It is an expression:

```kl hw targets=x86,linux,baremetal
use board;

struct Reading { lo: u16, hi: u16 }

shared var lo: u16 = 0;
shared var hi: u16 = 0;

every 5 ms {
    lo += 1;
    hi += 1;             // the two always move together
}

fn main() {
    var torn = 0;
    for _ in 0..2000 {
        // Read the pair with the handler held off, so they always agree.
        let r = critical { Reading { lo: lo, hi: hi } };
        if r.lo != r.hi { torn += 1; }
    }
    print("torn reads: ", torn, "\n");
}
```
```text output
torn reads: 0
```

Use `critical` for anything that must be seen as a whole: a pair of values,
a read-modify-write of several variables, a multi-word counter (for one
integer, the atomic operations below are lighter). Keep it short, since the handler
can't run meanwhile. Critical blocks nest (an inner one leaves interrupts off),
and in a handler, which already runs with interrupts off, `critical` has no
effect (klc warns).

### Updates and whole arrays

`count += 1` is a read, an add and a write. If the handler adds 1 between
`main`'s read and its write, `main` writes the old value plus one, and the
handler's update is lost. So `main` can't update a shared variable that a
handler writes, unless the handler is held off:

```kl fail
shared var count: u32 = 0;
shared var log: [4]u32 = [0; 4];

every 10 ms {
    count += 1;              // a handler: nothing interrupts it
    log[count % 4] = count;
}

fn main() {
    count += 1;
    count = count * 2;
    let c = log;
    print(c, "\n");
}
```
```text error
error: `count += 1` can lose an update: the `every` handler writes `count` too
help: use the atomic operation: `count.fetch_add(1);`
error: `count = ...` can lose an update: the value reads `count`, and the `every` handler writes it too
help: do it with the handler held off: `critical { count = count * 2; }`
error: copying all of `log` can see the handler's update half done: the `every` handler writes it
help: copy it with the handler held off: `critical { log }`, or read one element at a time
```

The two rules, for code of the main program outside `critical`:

- **Updates.** If a handler writes `x`, then `x += e` (and every other
  `op=`) is an error, and so are `x = e`, `x.store(e)` and
  `x.swap(e)` where `e` reads `x`. A `critical`
  or a `.load()` around the read alone doesn't help. Use an atomic
  operation (below), or put the whole statement in `critical`. The editor
  offers the fix.
- **Whole arrays.** If a handler writes the array `a`, then `let c = a;`,
  `for x in a`, `a == b`, `print(a)` and any other use of all of it (or of
  a whole row of it) is an error; and `a = b;` is one if a handler reads or
  writes `a`. Take a copy, `let c = critical { a };`, or go element by
  element (`for i in 0..a.len`).

Everything else stays as it was: reading one shared variable or element,
writing one with a value that doesn't read it (`count = 0;`), `a.len`, and
updating a variable that handlers only read. A handler needs none of this.

A function that both sides call is held to the rules if the main program
reaches it outside `critical`: the error is in the function, and a note says
where `main` calls it. The main program is all that doesn't run in a
handler: `main`, a `test fn`, an `export fn` C calls, and what they call. A
function named as a value (`let f = bump;`) counts as called outside
`critical`, wherever it is named, since it may be called later. The
condition of a `wait until` that sleeps (below) is tested with the handler
held off, so `wait until a == [1, 2, 3];` is fine; one that calls a function
polls instead, and isn't.

What runs without being called counts too: a `Drop`, where a value is
dropped, an `==` or a `Display` of yours, a call through a `dyn` (any type
the program makes one of). These rules run last: they report nothing while
the program has another error.

**What klc doesn't catch.** The rules look at one statement at a time. These
compile, and can go wrong in the same way; `critical` around all of it, or
an atomic operation, is the cure for each:

- **Check, then act**: `if n < 8 { n = 0; }`. The handler can run between
  the two.
- **A read kept in a local**: `let c = count; count = c + 1;`.
- **A read hidden in a call**: `count = next();`, where `next` reads
  `count`.
- **Read, then reset**: `total += ticks; ticks = 0;` loses a tick that comes
  in between. `total += ticks.swap(0);` doesn't.
- **Variables that belong together**, read one after the other, as `lo` and
  `hi` above. One shared struct is the cure (below).
- **Two fields in two `critical`s**: `same(critical { p.lo }, critical { p.hi })`
  reads them at two moments, and so do two functions that read one each.
  Copy all of it once: `let v = critical { p };`, then `v.lo` and `v.hi`.
  Two fields written in two `critical`s are the same mistake.
- **An array written one element at a time** by `main`, while the handler
  reads it.
- **Device registers** that both sides change: `Board.leds |= 1`, and a
  write of one field, are a read and a write of the register. Put `main`'s in
  `critical`.
- **What isn't Kl's**: C code, C's own signal handlers and threads, a device
  that writes memory (DMA), and `unsafe` code that turns interrupts on or
  uses a raw pointer to a shared variable outside `critical`.

### Shared structs

Values that belong together go in one shared struct (or tuple, or an enum
with values, or an array of those). It takes several loads to read one, so
the main program may use it only in `critical`, all of it or one field. A
handler uses it freely:

```kl hw targets=x86,linux,baremetal
use board;

struct Reading { raw: u16, at: u32 }

shared var last: Reading = Reading { raw: 0, at: 0 };
shared var ring: [4]Reading = [Reading { raw: 0, at: 0 }; 4];

every 5 ms {
    last = Reading { raw: last.raw + 2, at: last.at + 1 };
    let slot = &ring[last.at % 4];       // a handler may point into it
    *slot = last;
}

fn clear(r: *Reading) {
    r.raw = 0;
    r.at = 0;
}

fn main() {
    wait until last.at >= 3;             // tested with the handler held off
    let r = critical { last };           // a copy, used outside
    print(r.raw as u32 == r.at * 2, "\n");
    critical { clear(&ring[3]); }        // lent, inside
}
```
```text output
true
```

Without `critical` it is an error, and so is a view that is still in use
when its `critical` ends:

```kl fail
struct Reading { raw: u16, at: u32 }

shared var last: Reading = Reading { raw: 0, at: 0 };

every 10 ms {
    last.at += 1;
}

fn main() {
    print(last.at);
}
```
```text error
error: the shared struct `last` can be used only in `critical` or in a handler
note: it is several values, and a handler can change them between two uses
help: copy it with the handler held off: `critical { last.at }`
```

```kl fail
struct Reading { raw: u16, at: u32 }

shared var last: Reading = Reading { raw: 0, at: 0 };

every 10 ms {
    last.at += 1;
}

fn main() {
    let p = critical { &last };
    print(p.at);
}
```
```text error
error: this view of `last` is still in use after `critical` ends, where a handler can change `last`
help: use it inside the block, or copy the value out
```

These two rules hold whatever the handlers do, and in a program without any.
The condition of a `wait until` that sleeps counts as `critical`. One that
calls a function doesn't sleep: for an `Option`, `wait until opt != None;`
does, and `wait until (critical { opt }).is_some();` asks again and again. The atomic
operations aren't for a shared struct's fields in the main program: in
`critical`, `last.at += 1` does.

### Devices that must be ready

Some registers may be used only when their device is ready (`when` in the
register's declaration, chapter 17). If a handler uses the device too, it can come
between your look and your write, and make it busy again. So where a handler may do
that, a look counts only in the same `critical` as the access:

```kl fail hw
use board;
use uart;

every 1 s {
    uart.putc('.');
}

fn main() {
    wait until !Uart.status.tx_busy;
    Uart.tx_data = 'a';
}
```
```text error
error: `Uart.tx_data` can be written only when `!status.tx_busy`, and a handler may have changed that since the check
note: checked here
note: the `every` handler may use the device too, and can come between the check and this write
note: a write before that is lost
help: wait for it: `wait Uart.tx_data = 'a'`
```

`wait Uart.tx_data = 'a';` is right here: its last look and the write are in one
`critical`. `uart.putc` and the others of `lib/uart.kl` do the same.

In a handler nothing comes between, so a look before the access is enough, and so
is `wait REG`. But it holds the whole program up until the device is ready. For a byte
someone must type that can be forever, so `wait Uart.rx_data;` in a handler or
`critical` is a warning (`wait_without_timeout`). Add `within T ms`, or look first:

```kl hw targets=x86
use board;

shared queue typed: [16]u8;

every 1 ms {
    while !Uart.status.rx_empty {
        typed.push(Uart.rx_data);
    }
}

fn main() {
    let c = wait typed within 20 ms;
    print(c, "\n");
}
```
```text output
None
```

### Rules for handlers

A handler body, and every function it calls, must obey these. They are compile
errors, so you find out early:

- **No heap**: `alloc`, `free`, `append`, `clone` and `format` (and the
  methods built on them, below) are not allowed, because the interrupt may arrive while the main program is
  inside `malloc`. `print` is fine, of any value (a struct, an array, an
  `Option`): printing allocates nothing, and nor does `assert_eq`. A type
  with its own `impl Display` (chapter 11) prints by running that `fmt`,
  which must obey the rules too: `print` of a value whose `fmt` calls
  `format` or `free` is refused in a handler (the error is at the call in
  the `fmt`, and a note says the handler reaches it). So is a trait method called through a bound (`x.area()` with `T: Shape`)
  when the program has an `impl Shape` that allocates or frees, even if
  that `impl` is in another module: it is the worst case over the program's
  `impl`s, and an `impl` added elsewhere can make a handler stop compiling.
  `drop(x)` frees, so a handler can't use it either when the type owns
  memory; a type with only a `Drop` can be dropped there, by hand or in
  generic code, and its `drop` is checked as code the handler calls (it
  may not allocate or free). A generic `drop` of a `T` counts only for
  instances that own memory (`cmp.max` of two integers is fine in a
  handler, of two Strings it isn't).
  An operator or conversion of klc's own traits (chapter 12) is checked for
  the instance the handler uses: `a + b` on two `Fixed`s is fine in an
  `every`, though another `impl ops.Add` of the program allocates, and one
  that does is refused where the handler reaches it.
- **No automatic drop that frees memory**: an owner is dropped where its
  scope ends (chapter 6), and that is `drop(x)` too, so a handler, or a
  function it calls, can't end a scope holding a value that owns heap
  memory (a String, a `box`, a `[dyn]` array, a struct holding one). Only
  drops that still happen count: a value moved on every path, or known to
  be empty, is not dropped, so a handler may match an `Option<String>` that
  the compiler can see is `None` (one it makes there, not one a call
  returns). A type with only a `Drop` (it frees nothing) can be dropped in
  a handler, as by hand. The error names the place of the drop:

```kl fail
shared var n: i64 = 0;

fn note(s: String) {
    n += s.len;
}

every 10 ms {
    note([]);
}

fn main() {}
```
```text error
error: the `every` handler drops `s` when the function returns (a `String`), and that frees memory
note: `note` is called from the `every` handler
help: give the value up with `forget(...)`, or keep it out of the handler
```

```kl fail
struct Temp { deg: i64 }

impl Display for Temp {
    fn fmt(self, f: *Formatter) {
        let s = format(self.deg, " C");
        f.write(s);
    }
}

shared var n: i64 = 0;

every 10 ms {
    n += 1;
    print(Temp { deg: n });
}

fn main() {}
```
```text error
error: `format` can't be used in an interrupt or `every` handler, or in code it calls
is called from the `every` handler
```

```kl fail hw
use board;

shared var n: u32 = 0;

fn note() {
    var xs: [dyn]i64 = [];
    append(&xs, 1);
}

every 10 ms {
    n += 1;
    note();
}

fn main() {
    wait until n > 2;
}
```
```text error
error: `append` can't be used in an interrupt or `every` handler, or in code it calls
note: `note` is called from the `every` handler
```

The vector's methods (chapter 5) and `collect` (chapter 12) follow the
rule by what they do. `push`, `insert`, `extend`, `extend_from_slice`,
`reserve`, `collect`, `partition` and `unzip` allocate (or may), and are
refused. `push` and `insert` are `append` and are reported as it is, at
the call; `reserve` says `reserve`:

```kl fail
fn note() {
    var xs: [dyn]i64 = [];
    xs.push(1);
    xs.reserve(4);
    forget(xs);
}

every 10 ms {
    note();
}

fn main() {}
```
```text error
error: `append` can't be used in an interrupt or `every` handler, or in code it calls
error: `reserve` can't be used in an interrupt or `every` handler, or in code it calls
note: `note` is called from the `every` handler
```

`collect`, `partition`, `unzip` and `extend` are code of klc's library that
reaches `append`, so the error is at the handler, with a note at the
`append` in the library and notes naming the library function the handler
reaches and the calls to it:

```kl fail
shared var n: i64 = 0;

fn gather() {
    let v: [dyn]i64 = (0..3).collect();
    n += v.len;
    forget(v);
}

every 10 ms {
    gather();
}

fn main() {}
```
```text error
error: the `every` handler reaches `append` (the heap) in `[dyn]i64.from_iter<Range<i64>>`, through a trait's operation
note: `Range<i64>.collect<[dyn]i64>` is called from `gather`
note: `gather` is called from `every`
```

What allocates nothing and frees nothing is fine, checked at each
instance as the iterator methods are: `pop`, `remove`, `swap_remove`,
`truncate` and `clear` of a `[dyn]` of numbers (their elements need no
drop), and the ranges' `rev()`, `next_back`, `nth_back`, `rfind` and
`rfold`. A `[dyn]` that owns memory can't be `truncate`d or `clear`ed
there, as it can't be dropped. A handler has no `[dyn]` of its own to use
them on, though, since a `shared` variable can't be one: it takes one from
a global (a `var` the main program doesn't write) with `take`, and puts it
back:

```kl
shared var ticks: u32 = 0;
shared var total: i64 = 0;
var STASH: [dyn]i64 = [];

/// Nothing here allocates or frees: `pop`, `truncate` of numbers, and
/// `rev()` and `rfold` on ranges.
fn work(v: *[dyn]i64) -> i64 {
    let last = v.pop().unwrap_or(0);
    v.truncate(1);
    var s = 0;
    for i in (0..4).rev().map(|x| x * 2) {
        s += i;
    }
    last + s + (1..=3).rfold(0, |a, x| a * 10 + x)
}

every 1 ms {
    if ticks == 0 {
        var v = take(&STASH);
        total = work(&v);
        swap(&v, &STASH);
        forget(v);
    }
    ticks += 1;
}

fn main() {
    wait until ticks >= 3;
    print(total, "\n");
}
```
```text output
333
```

**Memory on bare metal.** `push`, `append` and `collect` grow a `[dyn]` by
doubling its room (4, 8, 16, ...), copying the elements into the new room, so
while it grows it holds up to twice what it ends with, and `collect` has
no way to know how many values are coming. On bare metal, where the heap is
the RAM after the program and running out of it panics with `out of
memory` (chapter 18), make the room once first: `reserve(n)`, then `push` or `extend`
(`reserve` rounds up to the same doubling, so the room may be larger than
`n`):

```kl
fn main() {
    // Growing by `push` or `collect` doubles the room: 4, 8, 16, ...
    let grown: [dyn]i64 = (0..100).collect();
    print(grown.len, " ", grown.cap, "\n");
    // `reserve` first takes the room once.
    var v: [dyn]i64 = [];
    v.reserve(100);
    v.extend((0..100).map(|x| x * 2));
    print(v.len, " ", v.cap, "\n");
}
```
```text output
100 128
100 128
```

- **Shared or private**: as above. A `shared var` may be an `f64` too (read
  and written whole, volatile), but has no atomic operations (a `bool` has
  some, below).
- **f64 is fine**: its arithmetic, methods and printing keep no state (no
  `errno`, no rounding mode: KlaussCPU's soft float is in the general
  registers, which the handler's entry saves), so a handler may compute
  with f64 while the main program does (tests/run/float_every.kl).
- **No waiting where nothing can run**: a `wait until` on a shared variable in
  a handler, or inside `critical`, or in a program with no handler at all, could
  never end.
- **No writes to `Timer.mask` in a bare-metal handler** (the CPU restores the
  mask when the handler returns, so the write would be undone).

## Atomic operations

`count += 1` on a shared variable is three steps: a load, an add, a store. A
handler that runs between the load and the store, and adds too, has its add
lost when the store writes the old value plus one (so klc refuses it, above).
`critical` prevents that; so do atomic operations, which are single steps no handler can come between,
and need no interrupts off. They are methods of a `shared` integer or bool
(or of an element of a shared array), with Rust's names:

```kl hw targets=x86,linux,baremetal
shared var events: u64 = 0;
shared var ticks: u32 = 0;

every 1 ms {
    events.fetch_add(1);
    ticks += 1;              // only the handler writes it: no atomics needed
}

fn main() {
    var mine: u64 = 0;
    while ticks.load() < 20 {
        events.fetch_add(1);
        mine += 1;
    }
    let (e, t) = critical { (events.load(), ticks.load()) };
    print("nothing lost: ", e == mine + t as u64, "\n");
}
```
```text output
nothing lost: true
```

| Method | Does | Gives |
|---|---|---|
| `x.load()` | reads | the value |
| `x.store(v)` | writes `v` | `()` |
| `x.swap(v)` | writes `v` | the old value |
| `x.compare_exchange(current, new)` | writes `new` if the value is `current` | `Ok(old)` if it wrote, else `Err(actual)` |
| `x.fetch_add(v)`, `fetch_sub`, `fetch_and`, `fetch_or`, `fetch_xor`, `fetch_max`, `fetch_min`, `fetch_nand` | writes the old value `op` v (`fetch_nand`: `!(old & v)`) | the old value |

A `shared` bool has Rust's `AtomicBool`'s: `load`, `store`, `swap`,
`compare_exchange`, `fetch_and`, `fetch_or`, `fetch_xor` and `fetch_nand`
(no arithmetic).

`compare_exchange` is the general tool: read, compute, and write only if no
one changed the value meanwhile, else try again.

```kl hw targets=x86,linux,baremetal
shared var level: u32 = 0;

/// Raises `level` to `n` if it is lower; returns what it was.
fn raise(n: u32) -> u32 {
    loop {
        let now = level.load();
        if now >= n {
            return now;
        }
        if level.compare_exchange(now, n).is_ok() {
            return now;
        }
    }
}

fn main() {
    print(raise(5), " ", raise(3), " ", level.load(), " ", level.fetch_max(9), "\n");
}
```
```text output
0 5 5 5
```

`x.fetch_update(f)` is that loop written once (Rust's): it reads, calls
the function `f` with the value, and writes what `f` gives with a
`compare_exchange`, calling `f` again with the new value if a handler
changed it meanwhile; `f` gives `None` to write nothing. It gives
`Ok(old)` when it wrote, `Err(current)` when `f` said `None`. With a
closure (chapter 7), `raise` is:

```kl hw targets=x86,linux,baremetal
shared var level: u32 = 0;

fn raise(n: u32) -> u32 {
    match level.fetch_update(|now| if now < n { Some(n) } else { None }) {
        Ok(old) => old,
        Err(now) => now,
    }
}

fn main() {
    print(raise(5), " ", raise(3), " ", level.load(), "\n");
}
```
```text output
0 5 5
```

`f` may run more than once, so it should only compute; closures, the
iterator methods that take one, the sorts and `Option`'s methods are all
fine in handlers (no heap), checked at each instance as the operators are.

They also work through a pointer to an integer, for memory a device or C
shares: `p.fetch_or(1)` with `p: *u32`, or `*raw u32` in `unsafe` (and only
`load` through a `*const u32`). On anything else, a plain operation is the
right one, and klc says so:

```kl fail hw
fn main() {
    var n: u32 = 0;
    n.fetch_add(1);
}
```
```text error
error: `fetch_add` is an atomic operation: it works on a `shared` variable, or through a pointer, and `n` is a local variable
```

### Orderings

Without an ordering every operation is sequentially consistent (`SeqCst`):
no memory access before it moves after it, nor after it before it, and all
such operations happen in one order everyone agrees on. Rust's weaker
orderings are in the `atomic` library (lib/atomic.kl), given as the
operation's last value, a constant:

| Ordering | For | Means |
|---|---|---|
| `Ordering.Relaxed` | any | atomic, nothing more: other accesses may move across it |
| `Ordering.Release` | a store, a read-modify-write | what was written before it isn't moved after it |
| `Ordering.Acquire` | a load, a read-modify-write | what is read after it isn't moved before it |
| `Ordering.AcqRel` | a read-modify-write | both |
| `Ordering.SeqCst` | any | both, and one order of all `SeqCst` operations (the default) |

`compare_exchange` takes two: the ordering when it writes, and when it
doesn't (which can't be `Release` or `AcqRel`: it wrote nothing). As in
Rust, a load can't be `Release` or `AcqRel` and a store can't be `Acquire`
or `AcqRel`. `atomic.fence(ordering)` is a fence on its own (`cpu.fence()`
is `atomic.fence(Ordering.SeqCst)`), and `atomic.compiler_fence(ordering)`
one for the compiler only.

The usual pattern publishes data with a flag: the writer stores the data,
then the flag with `Release`; a reader that sees the flag with `Acquire`
sees the data too. The counter, whose value alone matters, can be
`Relaxed`:

```kl hw targets=x86,linux,baremetal
use atomic.{Ordering};

shared var reading: u32 = 0;
shared var ready: bool = false;
shared var samples: u64 = 0;

every 2 ms {
    if !ready.load(Ordering.Relaxed) {
        reading.store(42, Ordering.Relaxed);
        ready.store(true, Ordering.Release);   // after the reading
    }
    samples.fetch_add(1, Ordering.Relaxed);
}

fn main() {
    while !ready.load(Ordering.Acquire) {}     // the reading after this
    print("read ", reading.load(Ordering.Relaxed), " after ", samples.load() > 0, "\n");
}
```
```text output
read 42 after true
```

When is a weaker ordering enough, and what does it buy? Honestly, on
KlaussCPU very little. It is one core that runs its instructions in order,
so whatever the ordering, a handler sees the program's memory accesses in
the order the program made them; and every access to a `shared` variable
is volatile, so the compiler doesn't reorder those among themselves
either. What an ordering still controls is the compiler moving the
program's other memory accesses (locals it keeps in memory, the heap,
memory behind pointers) across the atomic operation: a weaker one leaves
it free to, so `Release` and `Acquire` are enough exactly where the
pattern above needs them, and `Relaxed` where nothing else depends on the
value. A read-modify-write is the same call whatever its ordering (below),
and a fence costs no instruction, only that restriction on the compiler.
On the PC, x86's instructions differ little between orderings too. Write
the ordering the algorithm needs, as in Rust; leave it out when unsure.

### How they run

On the PC they are x86's atomic instructions. On KlaussCPU, a single core, a load and a store are plain ones;
a read-modify-write is a call of a small function: on bare metal it turns
interrupts off around the plain operation (klausscpu-runtime's atomic.c,
which klc links when the program, or a C file built with it, uses one);
under Linux, where user mode can't turn interrupts off, it is a loop of LR/SC
(load-reserved, store-conditional), which any interrupt or signal between the
two makes fail and repeat (musl's). One debugger note: stepping instruction by
instruction (`stepi`) inside that loop never gets through it, since each step
is an exception that cancels the reservation; step over the call instead.

## wait until on shared variables sleeps

In chapter 17, `wait until` polled a register. When the condition reads only
`shared` variables and locals (no registers, calls or pointers), only a
handler can make it true, so the wait doesn't poll. It tests the condition with
interrupts off. If it is false it sleeps until an interrupt is pending (the CPU's
`WAIT` instruction, or `sigsuspend` under Linux), lets the handler run, and tests
again. An interrupt between the test and the sleep can't be missed. That is why
`wait until count == 5` in the first example costs no CPU.

A condition that also reads a register (`wait until ticks > 3 ||
Board.switches != 0`) polls.

`wait 100 ms;` (chapter 17) sleeps too, and handlers run while it does. To do
something again and again at even times use `every`: a loop with a `wait`
in it takes the wait's time and its own work's.

## Tasks: several things in turn

Often a program has several jobs that mostly wait: blink a light, watch the
switches, print now and then. A **task** is a job written as if it were the only
one. Declare each at the top level, and start them with `run`:

```kl targets=x86,baremetal
shared queue readings: [8]i64;
var finished = false;

task measure {
    for i in 1..4 {
        wait 5 ms;
        readings.push(i * 10);
    }
}

task report {
    for _ in 0..3 {
        let r = wait readings;
        print("reading ", r, "\n");
    }
    finished = true;
}

task goodbye {
    wait until finished;
    print("the last one is taken\n");
}

fn main() {
    run measure, report, goodbye;
    print("all have ended\n");
}
```
```text output
reading 10
reading 20
reading 30
the last one is taken
all have ended
```

`run a, b;` starts the tasks named; `run;` starts every task in the program.
The line after it runs when all of them have ended. A task ends at its last line, or
with `return`. Most never end: `loop { ... }`. Then nothing after the `run` ever runs, and klc
warns if there is something (`run_never_returns`): make it a task too. A later `run` starts a task again
from its first line. A task in another module that is `pub` is `run lights.blink;`.

**Tasks take turns, and only at a `wait`.** One runs until it comes to a `wait`
of any kind, in its own code or in a function it calls. Then the next goes on. So:

- Between two waits nothing else changes your variables. `count += 1` in two
  tasks needs no `shared` and no `critical`.
- Across a `wait` everything may change. Look at a top-level variable again
  after it, rather than at a copy from before.
- So may a device: check that it is ready after the wait, not before, or let `wait Uart.tx_data = c;`
  do both. klc refuses the write if another task may have used the device meanwhile.
- **A task that never waits keeps the others from running.** In a long calculation
  put a `wait 0 ms;` into the loop: it gives the others a turn. klc warns of a `loop`
  without a wait, and of a `while` that only looks at a register or a variable until it
  changes (`task_never_waits`): `wait until` does that and lets the others run.

Handlers are another matter. An `every` still comes at any moment, so what it uses
with a task is `shared`, as before. When every task waits, the program sleeps
until a time is up or a handler has run.

The waits are those you know: `wait 20 ms`, `wait until COND`,
`wait QUEUE`, `wait change REG`, with `within` where they take it. In a program with
tasks `wait until` may wait for an ordinary variable, as `finished` above: another
task can change it. The first turn goes to the task named first.
In `critical` and in a handler no other task runs, so a `wait until` there that only
another task could end is an error, also if its condition calls a function.

Tasks run on the PC and on the board without Linux. Programs for the board's Linux
(`klausscpu-linux`) and for the Mac can't have them yet.

What a `wait` may not cross is a view of something a top-level variable owns, as
another task may free or grow it:

```kl fail
var names: [dyn]i64 = [];

task reader {
    let v = names[..];
    wait 1 ms;
    print(v[0], "\n");
}

task writer {
    names.push(1);
}

fn main() {
    run;
}
```
```text error
error: a view of `names`, a top-level variable that owns memory, is in use across this `wait`
note: because this program has tasks: others run at a `wait`, and one can free or grow what `names` owns
```

Take the view after the `wait`, or keep an index. A task's own locals are its own: views
of those are fine.

A change that begins before a `wait` and ends after it can undo another task's. klc
warns (`lost_update`) where it sees that within one assignment:

```kl targets=x86,baremetal
var sum: i64 = 0;

fn measure() -> i64 {
    wait 5 ms;
    10
}

task adds {
    sum = sum + measure();
}

task also_adds {
    sum += 1;
}

fn main() {
    run;
}
```
```text warning
warning: this can undo what another task writes to `sum`: it is read, then there is a wait, then it is written
```

`sum += measure();` is right: it reads `sum` after the wait. So is a program that keeps the
others out in its own way (`wait until !busy;`, `busy = true;`, and `busy = false;` after it); klc doesn't
see that, and `#[allow(lost_update)]` on the function or task says that it is so.

klc warns only if both are certain to mean the same place: the variable itself, the same field of it, or an element with the
same number (`led[2]`), written by a task that the same `run` starts. It doesn't see:

- the same over several lines: `let old = sum;`, a wait, `sum = old + 1;`, or a check
  before a wait of what is used after it;
- elements chosen by a variable (`led[i]`), and those of a `[dyn]`;
- a read or a write inside a function that is called, through a pointer, or through a
  method's `self`.

So whatever a task uses after a `wait`, let it read again after the `wait`.

`print("a ", wait q, " b\n")` prints its parts one by one, so another task's text may
come between (klc warns: `wait_in_print`). Take the value first: `let x = wait q;`. The serial
port's `uart.puts` sends its whole text before another task runs; two calls, or `uart.putc` for
each letter, can have another task's text between them.

### Their stacks, and what can go wrong

Each task has its own stack: 64 KB on bare metal (as much as `main`), 256 KB elsewhere. One that
overflows ends the program with a message:

```text
panic at main.kl:3:4: the task `greedy` overflowed its stack of 64 KB
```

On bare metal nothing in the hardware catches that, so in a program with tasks
klc puts a short check at the start of each function that might need much stack. It costs 6
to about 15 instructions a call. In the ordinary programs measured that was 0 to 8 % more
instructions, and 20 to 60 % in ones that do little but call small functions. A small
function that mostly returns at once can cost more still.
Programs without tasks have no check.

A handler runs on the stack of the task it interrupts, so its functions are checked too:
the message then says `in an interrupt's handler`. C code you link in has no check of its
own; there klc looks at the next `wait`, and an overflow by more than 4 KB can go unseen.
Keep deep recursion in C out of tasks.

If every task waits for something only another task could do, none can go on. The
program says so and ends:

```kl exit=101 targets=x86
var a = false;
var b = false;

task one {
    wait until a;
    b = true;
}

task two {
    wait until b;
    a = true;
}

fn main() {
    print("starting\n");
    run;
}
```
```text output
starting
```
```text
deadlock: every task is waiting, and nothing can wake one
  task `one` at main.kl:5:5
  task `two` at main.kl:10:5
```

- `run` belongs in `main`, or in a function `main` calls: not in a task, a handler or `critical`.
- In `critical` and in handlers no other task gets a turn, so a wait for one there is an error.
- A task takes no arguments and gives nothing back. Two tasks alike can each call one function
  with their own arguments.
- A panic in a task ends the whole program; the message ends with ``in task `NAME` ``.
- A C function that calls back into Kl may come to a `wait` there: that is fine in a task, as long as
  the C code can bear being left in the middle and entered again by another task.

## interrupt: bare metal only

On bare metal a program can have an `interrupt` handler for each of
KlaussCPU's four interrupt sources. The timer is source 0, `Timer.tick`:

```kl hw targets=baremetal
use board;

shared var ticks: u32 = 0;

interrupt Timer.tick {
    ticks += 1;
}

fn main() {
    Timer.period = 100_000;      // 100 MHz cycles: every millisecond
    Timer.mask.timer = 1;        // unmask the source
    wait until ticks >= 50;
    Timer.mask.timer = 0;
    print("ticks: ", ticks, "\n");
}
```
```text output
ticks: 50
```

Before `main`, the start-up code stores each handler's address in the
source's vector register. **Unmasking is the program's job**: set the device
up (`Timer.period`), then set the source's `mask` bit when you are ready, and
clear it to stop. A handler runs with interrupts off and may `return`.

The timer runs from reset, so a tick may be waiting already when you unmask
it. The handler then runs at once, and the first full period comes after that.
(The start-up code of `every` lets such a tick go.)

| Handler | Source | Acknowledge |
|---|---|---|
| `Timer.tick` | 0, the periodic timer (`Timer.period` cycles) | none; the dispatch clears it |
| `Timer.blitter` | 1, the blitter's DONE | written for you: `Blit.status = 2` |
| `Timer.int2` | 2, Ethernet and the SD controller | none: clear the device's pending bits yourself |
| `Timer.vsync` | 3, VGA vertical sync | written for you: `Vga.status = 2` |

Sources 1 to 3 are level-triggered: if the device's pending bit isn't cleared
before the handler returns, it runs again at once. At most one handler per
source, and `every` uses source 0, so a program can't have both `every`
and `Timer.tick`.

Under Linux the kernel owns every source a program could use, so an
`interrupt` is an error that points to `every`:

```kl fail hw
use board;

interrupt Timer.tick {
}

fn main() {}
```
```text error
error: `interrupt` handlers are for bare metal only (`--target klausscpu-none`)
note: for periodic work use `every N ms { ... }`: it runs from a timer signal under Linux
```

The compiler saves all sixteen registers in the handler's entry, so the
handler body is ordinary Kl.

A handler may call through a trait object (chapter 11) of its own locals,
`*dyn Tr` and `*const dyn Tr`: every function the call's slot holds in the
program (the method of each type made into that trait object anywhere) is
checked by the handler rules, so a type coerced elsewhere whose method
allocates makes the handler refused, the chain named. `box e` and a `box
dyn`'s drop are heap use. A callback table of `box dyn` handlers lives in
`main`'s locals and is called from `main`'s loop (`wait change`, as
examples/dyn_switches.kl does): a handler can't share an owner with
`main`, and a call through a top-level table keeps a view of its heap
across the call (chapter 6).

## wait change: sleeping until a register changes

`wait until cond` polls. To wait for a register, or a field of one, to change,
use `wait change`, with an optional timeout:

```kl hw mock="0xf0040008=0x1,0xf0040008@3=0x9,0xf0040008@12=0x8,0xf0040008@14=0xA,0xf0040008@16=0x2"
use board;

fn main() {
    var sw = Board.switches;
    print("start: ", sw, "\n");
    // Wait up to 5 s for any switch to change.
    let now = wait change Board.switches from sw within 5 s else { 0xFFFF };
    print("changed to ", now, "\n");
    sw = now;
    // One switch: a bool field. It is already up, so from `false` ends at once.
    let up = wait change Board.switches.sw3 from false within 100 ms else { false };
    print("sw3 up: ", up, "\n");
    // Nothing changes for a while: the else block runs after 50 ms.
    wait change Board.switches from sw within 50 ms else { print("idle\n"); };
    // Without a timeout, wait as long as it takes.
    sw = wait change Board.switches from sw;
    print("finally ", sw, "\n");
    // Count the changes until the switches are quiet for 30 ms.
    var n = 0;
    loop {
        sw = wait change Board.switches from sw within 30 ms else { break };
        n += 1;
    }
    print(n, " more changes\n");
}
```
```text output
start: 1
changed to 9
sw3 up: true
idle
finally 8
2 more changes
```

(The `mock=` script plays the part of someone flipping switches: after so many
reads, the register reads a new value. On the board you flip the real ones.)

`wait change REG [from OLD] [within T ms|s [else { ... }]]` is an expression:

- **REG** is `Dev.reg` or `Dev.reg.field`. Only those bits are compared.
- **`from OLD`** is the value to differ from. Without it, the register is read
  when the wait starts and the wait is for the *next* change. A change between
  your last look and the wait is then missed, which `from` avoids: keep the
  last value you saw, as above.
- **`within T ms`** (or `s`) gives a timeout. `T` is any integer expression, so
  you can compute the time left. 0 checks once; a negative `T` counts as 0.
  An `else` block after it runs when the time passes without a change.
- **The value** is the register's (or field's) new value, or the `else` block's.
  The `else` block has the same type (`else { sw }`), or never completes
  (`break`, `return`), or gives nothing, in which case the whole expression
  gives nothing and is a statement. Without `within` it is always the new
  value. With `within` and no `else`, it is an `Option` (chapter 9):
  `Some(new value)`, or `None` when the time is up.
- The register must be readable and not `consuming`, since each sample is a
  read.

The `Option` form suits a loop that ends on a timeout, or a caller that
decides what a timeout means; the `else` form, a timeout that has an obvious
value or a way out:

```kl hw mock="0xf0040008=0x1,0xf0040008@2=0x3,0xf0040008@4=0x7"
use board;

/// The switches' next value, if they change from `old` within `limit` ms.
fn next_change(old: u16, limit: i64) -> Option<u16> {
    wait change Board.switches from old within limit ms
}

fn main() {
    var sw = Board.switches;
    var n = 0;
    while let Some(now) = next_change(sw, 30) {
        print("now ", now, "\n");
        sw = now;
        n += 1;
    }
    print(n, " changes, then 30 ms of quiet\n");
    let Some(v) = (wait change Board.switches from sw within 10 ms) else {
        print("no change\n");
        return;
    };
    print("unreachable ", v, "\n");
}
```
```text output
now 3
now 7
2 changes, then 30 ms of quiet
no change
```

(In a let-else the wait is in parentheses: an `else` right after it would
be the wait's own.)

### Under Linux and on bare metal

- **Linux**: `wait change` uses the driver's `KLMMIO_WAIT`, which samples the
  register in the kernel about every 10 ms, so the program **sleeps** until
  the change. The register must be `waitable`: in `lib/board.kl` that is only
  `Board.switches` (and its fields), the one input that changes by itself:

```kl fail hw flags="--target klausscpu-linux"
use board;

fn main() {
    let v = wait change Board.leds;
}
```
```text error
error: can't wait for `Board.leds` to change in a klausscpu-linux program: `Board.leds` isn't `waitable`
```

  A signal ends the call early (`every`'s `SIGALRM`), and the runtime goes on
  for the time left, so a timeout lasts as long as it says. On a kernel
  without the call, or for a register the driver can't wait for, the runtime
  polls (a read every 10 ms) instead.
- **Bare metal**: a loop of volatile reads timed by `Timer.clock_ms`. It doesn't
  touch interrupts, so handlers run while it polls. Any readable register can be
  waited for.
- **The PC**: the mock models the driver, with the changes `KL_MMIO_MOCK`
  scripts.

Waiting is allowed in `every` and interrupt handlers, but it holds up the
program for as long as it waits there.

## Why Linux and bare metal differ

Linux owns the timer, the Ethernet and SD interrupts, and the video interrupt.
The one free source (the blitter's) can't be given to user space, because the
blitter writes to any physical address. The devices a Linux program may use,
the LEDs, switches, 7-segment display and RGB LEDs, have no interrupt lines.
So under Linux the only asynchrony is `every`, built from a signal, and
`wait change` is the way to react to a switch without burning CPU. On bare
metal you have the interrupt controller to yourself.

## Testing handlers

A `test fn` with `use mock;` runs `every` handlers, waits and queues on a clock
of its own: `mock.run_for(20 ms);` (chapter 15).

## Exercises

1. Write an `every 500 ms` handler that toggles LED 0, with `main` printing
   "alive" after 5 toggles. Which variable must be `shared`?
2. Count the number of switch changes in 10 seconds, with `wait change` and a
   deadline computed from `Timer.clock_ms`. *(Hint: pass the time left as the
   `within` value, and `break` in the `else`.)*
3. On bare metal, use the `Timer.tick` handler to blink the LEDs every 250 ms.
   Then try `every` and `interrupt Timer.tick` in one program and read the
   error.
4. Keep the largest value an `every` handler has seen in a `shared var` with
   `fetch_max`, while the main program reads it with `load`. Then do the
   same with `+=` and `critical` instead, and compare.
