# 15. A worked project: a reaction-time game

This chapter builds one program in four steps: a game that lights the LEDs
after a random delay and times how fast you flip a switch. It uses most of
what the guide has covered: registers and fields, a tagged union and `match`,
`wait until` and `wait change`, an `every` handler, and it runs under Linux
on the board and bare metal.

The rules:

- Three rounds. In each, all 16 LEDs light after a random delay of 0.3 to 1
  second, and you flip switch 0 up as fast as you can.
- Flipping it before the light is **too soon**. Taking more than a second is
  **too slow**.
- RGB LED 1 rates the round: green for under 250 ms, orange for slower, red
  for too soon, blue for too slow. The 7-segment display shows the round
  number and your time in milliseconds. RGB LED 2 flashes to show the game is
  alive.

## How the tests play

A game needs a player. On the PC the mock plays the part: the `mock=` setting
on each block says when switch 0 changes (the register reads a new value after so
many reads). **The mock's clock moves one tick per read**, so every
"reaction" on the PC is 1 ms. On the board you will see human times. On bare
metal, in the emulator, the switches never change, so each round ends as too
slow. The tests check both, as the `text output` and `text uart` blocks show.

## Step 1: light, wait, measure

```kl hw targets=x86,linux mock="0xf0040008@1=0x1"
use board;

fn main() {
    Board.leds = 0xFFFF;                       // go!
    let t0 = Timer.clock_ms;
    wait change Board.switches.sw0 from false; // sleep until switch 0 goes up
    let ms = Timer.clock_ms - t0;
    Board.leds = 0;
    print("reaction: ", ms, " ms\n");
}
```
```text output
reaction: 1 ms
```

`Board.switches.sw0` is a bool field of the switches register. `wait change
... from false` waits until it is not `false`. With no timeout, a player who
never flips it waits for ever, and under Linux the program sleeps in the kernel
without using the CPU. Both `Board.switches` and `Timer.clock_ms` are on the
Linux whitelist, so this runs on the board as root.

## Step 2: outcomes

A round can end three ways, and only one of them has a number. That is a
tagged union (chapter 7):

```kl hw mock="0xf0040008@1=0x1" targets=x86,linux,baremetal max-instructions=300000000
use board;
use display;

enum Outcome { Reaction(i64), TooSoon, TooSlow }

/// The RGB colour (0xRGB, four bits each) that rates an outcome.
fn colour(o: Outcome) -> u16 {
    match o {
        Outcome.Reaction(ms) if ms < 250 => 0x0F0,   // green: quick
        Outcome.Reaction(_) => 0xF80,                // orange: slow
        Outcome.TooSoon => 0xF00,                    // red: cheated
        Outcome.TooSlow => 0x00F,                    // blue: asleep
    }
}

fn play() -> Outcome {
    Board.leds = 0xFFFF;
    let t0 = Timer.clock_ms;
    let pressed = wait change Board.switches.sw0 from false within 1 s else { false };
    if !pressed {
        return Outcome.TooSlow;
    }
    Outcome.Reaction((Timer.clock_ms - t0) as i64)
}

fn main() {
    let o = play();
    Board.leds = 0;
    Rgb.led1 = colour(o);
    match o {
        Outcome.Reaction(ms) => {
            Seg7.all = display.bcd(ms as u32);
            print("reaction: ", ms, " ms\n");
        }
        Outcome.TooSoon => print("too soon\n"),
        Outcome.TooSlow => print("too slow\n"),
    }
}
```
```text output
reaction: 1 ms
```
```text uart
too slow
```

Things to notice:

- `play` returns an `Outcome`. The timeout is a `wait change` with an `else`
  that gives `false`; `if !pressed { return Outcome.TooSlow; }` turns that into
  the outcome.
- `colour` is a `match` on the outcome: the guard `if ms < 250` separates quick
  from slow reactions. The compiler checks that every variant is covered.
  Delete the `TooSlow` arm and see.
- The RGB value is a whole 12-bit `Rgb.led1` write of `0xRGB`, four bits per
  channel, which is simpler than three field writes (three read-modify-writes).
- The display wants a nibble per decimal digit, so `display.bcd` converts:
  1234 becomes `0x1234`. `use display;` (chapter 12) brings in the display
  module; its items are written `display.name`.

## Step 3: rounds, a random delay, cheating

Now the whole game: a loop of rounds, a random delay before the light, a check
for an early press, and the best time.

```kl hw mock="0xf0040008@2=0x1,0xf0040008@4=0x0,0xf0040008@5=0x1,0xf0040008@7=0x0,0xf0040008@9=0x1" targets=x86,linux,baremetal max-instructions=1500000000
use board;
use display;

let ROUNDS: i64 = 3;
let DELAY_MIN_MS: i64 = 300;      // the light goes on 0.3 to 1 s after the start
let DELAY_SPREAD_MS: i64 = 700;
let TIMEOUT_MS: i64 = 1000;       // slower than this and the round is lost

enum Outcome { Reaction(i64), TooSoon, TooSlow }

var seed: u64 = 12345;

/// A small linear congruential generator: random enough for a delay.
fn next_delay() -> i64 {
    seed = (seed * 1103515245 + 12345) & 0x7FFF_FFFF;
    DELAY_MIN_MS + ((seed >> 8) % DELAY_SPREAD_MS as u64) as i64
}

/// The RGB colour (0xRGB, four bits each) that rates an outcome.
fn colour(o: Outcome) -> u16 {
    match o {
        Outcome.Reaction(ms) if ms < 250 => 0x0F0,   // green: quick
        Outcome.Reaction(_) => 0xF80,                // orange: slow
        Outcome.TooSoon => 0xF00,                    // red: cheated
        Outcome.TooSlow => 0x00F,                    // blue: asleep
    }
}

fn play() -> Outcome {
    // Switch 0 must be down to start: say so, rather than wait in silence.
    if Board.switches.sw0 {
        print("switch 0 is up: flip it down to start\n");
        wait change Board.switches.sw0 from true;
    }
    Board.leds = 0;
    let start = Timer.clock_ms;
    let delay = next_delay() as u64;
    wait until Timer.clock_ms - start >= delay;
    if Board.switches.sw0 {
        return Outcome.TooSoon;          // it was already up: no waiting for the light
    }
    Board.leds = 0xFFFF;                 // go!
    let t0 = Timer.clock_ms;
    let pressed = wait change Board.switches.sw0 from false within TIMEOUT_MS ms else { false };
    if !pressed {
        return Outcome.TooSlow;
    }
    Outcome.Reaction((Timer.clock_ms - t0) as i64)
}

fn main() {
    seed ^= Timer.clock_ms;
    var best: Option<i64> = None;
    for round in 1..ROUNDS + 1 {
        let o = play();
        Board.leds = 0;
        Rgb.led1 = colour(o);
        print("round ", round, ": ");
        match o {
            Outcome.Reaction(ms) => {
                Seg7.all = (round as u32) << 28 | display.bcd(ms as u32);
                print(ms, " ms\n");
                if best.is_none() || ms < best.unwrap() { best = Some(ms); }
            }
            Outcome.TooSoon => print("too soon\n"),
            Outcome.TooSlow => print("too slow\n"),
        }
    }
    match best {
        Some(ms) => print("best: ", ms, " ms\n"),
        None => print("best: none\n"),
    }
    Seg7.blank.trigger();
    Rgb.led1 = 0;
}
```
```text output
round 1: 1 ms
switch 0 is up: flip it down to start
round 2: too soon
switch 0 is up: flip it down to start
round 3: 1 ms
best: 1 ms
```
```text uart
round 1: too slow
round 2: too slow
round 3: too slow
best: none
```
```text io
LEDS 0x0000
LEDS 0xffff
LEDS 0x0000
RGB1 0x00f
LEDS 0x0000
LEDS 0xffff
LEDS 0x0000
RGB1 0x00f
LEDS 0x0000
LEDS 0xffff
LEDS 0x0000
RGB1 0x00f
SEG_BLANK
RGB1 0x000
```

(The last block is the emulator's device log: the LEDs lit and cleared, RGB 1
set to blue, and the display blanked at the end.)

What this step adds, and why:

- **Top-level constants** (`let ROUNDS ...`) name the game's numbers. They are
  constants the compiler works out, and one may use another: `let
  LATEST_MS = DELAY_MIN_MS + DELAY_SPREAD_MS;` would be one too.
- **A random delay** from a linear congruential generator: `seed` is a
  top-level `var` that `next_delay` changes. Every integer type wraps, so the
  multiplication is fine, and `& 0x7FFF_FFFF` keeps it to 31 bits. It is seeded
  from `Timer.clock_ms` in `main`, so each run differs on the board.
- **The delay polls the clock**: `wait until Timer.clock_ms - start >= delay`.
  That costs CPU while it waits, and is the right tool when the thing to wait
  for is time. It also keeps the PC run deterministic, since the mock's clock
  advances on every read. (On the board you could sleep through the delay with
  `wait change Board.switches.sw0 from false within delay ms else { ... }`,
  and also catch a press that comes and goes during it.)
- **A check at the end of the delay**: if switch 0 is already up, the player
  didn't wait for the light.
- **Making the player reset**: `play` starts by waiting for switch 0 to go
  down, with a plain `wait change ... from true`. It says so first: a program
  that waits in silence looks hung. (In the PC run the mock leaves switch 0
  up after rounds 1 and 2, so the message shows twice.)
- **The display**: `(round as u32) << 28 | display.bcd(ms as u32)` puts the round
  number in the top digit and the time in the four low digits.
- **`print` and `match`** on the outcome; `best` tracks the lowest reaction,
  an `Option` (chapter 9): `None` until a round has a time. (The finished
  examples/reaction.kl, from before Kl had `Option`, uses -1 for that.)

`for round in 1..ROUNDS + 1` is an `i64` loop (both bounds are `i64`), so
`round as u32` converts it for the display.

## Step 4: a heartbeat with `every`

A game that waits silently looks dead. Add a flashing RGB LED 2, driven by
an `every` handler (chapter 14), which works the same under Linux and bare metal:

```kl fragment
/// RGB LED 2 flashes blue while the game runs. Only the handler uses `beat`,
/// so it needn't be `shared`.
var beat: u16 = 0;

every 250 ms {
    beat ^= 0x00F;
    Rgb.led2 = beat;
}
```

Put that before `main`, and `Rgb.led2 = 0;` at the end of `main`. The complete
program is `examples/reaction.kl`, which `cargo test` also builds for the
PC, the board's Linux and bare metal, and runs on the PC and the emulator.

Two things make it safe:

- `beat` is used only by the handler, so it needn't be `shared`. The main
  program never touches `Rgb.led2`, so the handler and `main` write different
  registers.
- Under Linux the body runs in a `SIGALRM` handler, so it may only use
  async-signal-safe things, and a register write is one (an `ioctl`). It doesn't
  allocate, which the compiler would reject.

## Running it on the board

```sh
klc build reaction.kl -o reaction
scp reaction root@board:/data/
ssh root@board /data/reaction
```

Run it as root, and flip switch 0 up when the LEDs light. To run the same
source bare metal:

```sh
klc build reaction.kl --target klausscpu-none -o reaction.elf
klausscc -i reaction.elf -s -m
```

You have to flip the switch while the UART shows the game. It replaces Linux
until the next boot.

## Exercises

1. Show the best time on the LEDs at the end, as a bar: one LED per 50 ms, up
   to 16. *(Hint: `(1 << n) - 1` has `n` low bits set, and `Board.leds` is a
   `u16`, so watch the types.)*
2. Make the game end early, on the first "too soon". Which statement leaves the
   `for` loop? What happens to the remaining rounds?
3. Replace the polling delay with `wait change ... within delay ms else { ... }`
   so that a press during the delay counts as too soon even if the switch is
   back down by the time the light comes on. Try it on the PC: why does the
   mock's script make this test timing-dependent? *(Hint: samples are taken
   every 10 ms of real time.)*
