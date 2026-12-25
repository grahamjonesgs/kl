# 15. Testing your code

Kl has three things for checking that code does what you meant:

- `print` shows any value: a struct as `Point { x: 1, y: 2 }`, an
  `Option` as `Some(3)` ([chapter 1](01-getting-started.md) and
  [chapter 5](05-structs-arrays-slices-strings.md) have the whole format);
- `assert`, `assert_eq` and `assert_ne` stop the program with a panic, and
  say why, when something that should hold doesn't;
- `test fn` declares a test, and `klc test FILE.kl` runs every test of a
  program and its modules, each on its own, and says which failed.

## Assertions

`assert(condition)` panics if the condition is false, with its location and
the condition as you wrote it. `assert(condition, message)` panics with the
message instead (a str or a String; `format` builds one from any values):

```kl exit=101
fn average(xs: []const i64) -> i64 {
    assert(xs.len > 0, "average of nothing");
    var sum = 0;
    for x in xs {
        sum += x;
    }
    sum / xs.len
}

fn main() {
    let a = average([2, 4, 9][..]);
    assert(a == 5);
    print("average ", a, "\n");
    let none: [0]i64 = [];
    print(average(none[..]), "\n");
}
```
```text output
average 5
```
```text stderr
:2:5: average of nothing
```

(The message is `panic at FILE:2:5: average of nothing`: the file, line
and column of the `assert`.)

`assert_eq(left, right)` panics if the two aren't equal (by `==`, so
they must be of one type that `==` compares: every type does, chapter 5),
and prints both. `assert_ne` panics if they are equal. Strings in the
values are quoted, so that a space or a newline at the end shows:

```kl exit=101
struct Point { x: i32, y: i32 }

fn mirror(p: Point) -> Point {
    Point { x: p.y, y: p.x }
}

fn main() {
    assert_eq(mirror(Point { x: 1, y: 2 }), Point { x: 2, y: 1 });
    assert_ne(mirror(Point { x: 3, y: 3 }), Point { x: 0, y: 0 });
    let name: Option<str> = Some("Ada ");
    assert_eq(name, Some("Ada"));
}
```
```text stderr
assertion failed: left == right
  left: Some("Ada ")
 right: Some("Ada")
```

after `panic at FILE:LINE:COL: `, the location of the `assert_eq`.

Each side is evaluated once, before the comparison, so a side with an
effect (a call that changes something) has it once, and the value printed
is the value compared. Nothing is moved: `assert_eq(s, t)` with two Strings
leaves both where they were.

Assertions work on every target, bare metal too (the panic goes to the
UART), and in interrupt and `every` handlers: printing a value needs no
heap. They are always checked: there is no build that leaves them out.

`unwrap` and `expect` on a `Result` that is an `Err` say what the error was
(chapter 9's panics, now with the value):

```kl exit=101
use text;

fn main() {
    let n = text.parse_int("12").expect("the count");
    print(n, "\n");
    let m = text.parse_int("1x").expect("the size");
    print(m, "\n");
}
```
```text output
12
```
```text stderr
the size: Bad
```

## Tests

A test is a function marked `test fn`. It takes nothing, and returns
nothing or a `Result<(), E>`:

```kl test=shapes.kl
struct Rect { w: i64, h: i64 }

fn area(r: Rect) -> i64 {
    r.w * r.h
}

fn square(side: i64) -> Rect {
    Rect { w: side, h: side }
}

test fn area_of_a_rectangle() {
    assert_eq(area(Rect { w: 3, h: 4 }), 12);
}

test fn a_square_is_a_rect() {
    assert_eq(square(5), Rect { w: 5, h: 5 });
    assert_eq(area(square(0)), 0);
}
```

`klc test shapes.kl` builds a test program of the file's tests and runs
each one in a process of its own, then says how it went:

```text output
ok    area_of_a_rectangle
ok    a_square_is_a_rect
2 passed, 0 failed
```

A test passes when it returns (with `Ok(())`, for one that returns a
`Result`), and fails when it panics, returns an `Err`, ends the program
before it gets to its end (`os.exit`, even `os.exit(0)`: `the test exited
before finishing`), or runs out of time. The file needs no `main`:
a file of functions and their tests is enough. If it has one, `klc test`
checks it but doesn't run it.

A test is part of the program for the compiler: `klc build` checks its
body (types, ownership, borrows) like any function's, so a test can't rot
unnoticed. But it doesn't build it into the program, and nothing else can
call it, so tests cost the program nothing.

### When a test fails

Each failure says where, and why, in parentheses: a panic's own location
and message, or (when nothing panicked) where the test is declared and
what happened. The rest of a long message follows, and then what the test
printed:

```kl test=parse.kl exit=1
use text;

/// Two integers with a comma between them: "3,4".
fn parse_pair(s: str) -> Option<[2]i64> {
    let at = text.find_char(s, ',')?;
    let Ok(a) = text.parse_int(s[..at]) else { return None; };
    let Ok(b) = text.parse_int(s[at + 1..]) else { return None; };
    Some([a, b])
}

test fn two_numbers() {
    assert_eq(parse_pair("3,4"), Some([3, 4]));
}

test fn no_comma() {
    assert_eq(parse_pair("7"), None);
}

test fn a_space_after_the_comma() {
    let line = "5, 6";
    print("parsing \"", line, "\"\n");
    assert_eq(parse_pair(line), Some([5, 6]));
}
```
```text output
ok    two_numbers
ok    no_comma
FAIL  a_space_after_the_comma (parse.kl:22:5: assertion failed: left == right)
        left: None
       right: Some([5, 6])
      --- output
      parsing "5, 6"
2 passed, 1 failed
```

`parse_int` takes digits only, so `" 6"` isn't a number: `text.trim` the
parts first, and the test passes.

`klc test` exits with status 0 only if every test it ran passed, so a
script or a build can use it as a check. A `--filter` that matches no test
is a failure too (`no test matches`), so that a misspelt name can't pass.

### Options

| Option | |
|---|---|
| `--filter TEXT` | run only the tests whose name contains TEXT (with `--exact`, the test named TEXT) |
| `--timeout SECONDS` | each test's limit (default 10): a test still running then is stopped and fails (`timed out after 10 s`) |
| `--checked` | a checked build (chapter 6): a test that uses freed memory fails with what it did, and one that leaks fails with the leak report's line |
| `--leak-check` | a test that leaves heap blocks (or files) behind fails: `leak check: 1 allocations outstanding (...)` |
| `-O0` ... `-O3`, `-g`, `--mmio`, C files, `-l` | as for `klc build` |
| `--target klausscpu-none` | bare metal: each test runs on the klausscc emulator |
| `-- ARGS...` | the arguments each test's process gets (`os.args()`) |

Each test runs in a process of its own (on bare metal, a run of the
emulator of its own), so a test that panics, exits or loops doesn't stop
the others, and every test starts from the program's initial state: the
top-level variables have their initial values, and nothing another test
allocated is there. Anything a test starts in the background is stopped
with it. Its standard input is empty, and what it prints is
kept and shown only if it fails.

### Tests that return a Result

A test that returns a `Result<(), E>` can use `?`: an `Err` fails the test,
and the error is printed:

```kl test=config.kl exit=1
use text;

enum ConfigError { Missing, Bad }

fn port(s: str) -> Result<i64, ConfigError> {
    let Some(at) = text.find(s, "port=") else { return Err(ConfigError.Missing); };
    let Ok(n) = text.parse_int(s[at + 5..]) else { return Err(ConfigError.Bad); };
    Ok(n)
}

test fn reads_the_port() -> Result<(), ConfigError> {
    assert_eq(port("port=8080")?, 8080);
    Ok(())
}

test fn reads_a_short_port() -> Result<(), ConfigError> {
    assert_eq(port("port=80 ")?, 80);
    Ok(())
}
```
```text output
ok    reads_the_port
FAIL  reads_a_short_port (config.kl:16:9: the test returned Err(Bad))
1 passed, 1 failed
```

The location is the test's own, since nothing panicked: the `?` returned
the `Err` from inside it.

## Tests in modules

A module's tests sit next to its functions, and `klc test` on a program
runs the tests of the program's own file and of every module it uses.
A module's tests are named `module.name`:

```kl module=geometry
pub struct Point { pub x: i64, pub y: i64 }

pub fn taxicab(a: Point, b: Point) -> i64 {
    abs(a.x - b.x) + abs(a.y - b.y)
}

fn abs(n: i64) -> i64 {
    if n < 0 { -n } else { n }
}

test fn taxicab_is_symmetric() {
    let a = Point { x: 1, y: 5 };
    let b = Point { x: -2, y: 3 };
    assert_eq(taxicab(a, b), taxicab(b, a));
    assert_eq(taxicab(a, b), 5);
}

test fn abs_of_the_minimum() {
    assert_eq(abs(-9223372036854775807 - 1), -9223372036854775807 - 1);
}
```

A test in a module can use the module's private items (`abs` above), as
any function of the module can. The program:

```kl test=main.kl
use geometry;

fn main() {
    let d = geometry.taxicab(geometry.Point { x: 0, y: 0 }, geometry.Point { x: 3, y: 4 });
    print(d, "\n");
}

test fn from_the_origin() {
    let o = geometry.Point { x: 0, y: 0 };
    assert_eq(geometry.taxicab(o, geometry.Point { x: 3, y: 4 }), 7);
}
```
```text output
ok    from_the_origin
ok    geometry.taxicab_is_symmetric
ok    geometry.abs_of_the_minimum
3 passed, 0 failed
```

(`abs` of the smallest i64 wraps back to itself, as `-` wraps: chapter 2.)

klc's own libraries (`text`, `fmt`, `random`, `display`) have tests too,
but a program's `klc test` doesn't run them: they test klc, not your
program. `klc test lib/text.kl`, in klc's checkout, runs one library's.

## On bare metal and on the board

`klc test FILE.kl --target klausscpu-none` builds the tests for bare metal
and runs each one on the klausscc emulator, which gets the test's number
on the UART. What a test prints, and a panic, come back over the UART as
they would on the board. `--timeout` is wall-clock time here too.

klc on the board (chapter 1) runs `klc test` natively: it builds for the
board's Linux and runs each test there. klc on the PC runs tests on the
PC or the emulator only; to test on the board's Linux, copy the files
there and run its klc.

## In VS Code

"Kl: Run tests" runs `klc test` on the active file, in the terminal panel,
and each failing test goes to the Problems view at the panic's line (or
the test's). A **Run test** link above each `test fn` runs that test
alone. Chapter 22 has the details.

## What tests don't do (yet)

- No set-up and tear-down functions, and no tests run in parallel: each
  test is a process, one after another.
- No benchmarks, and no tests that must panic (`should_panic`): a test that
  checks a panic needs a program of its own (tests/run's `// exit: 101`).
- A test can't take parameters; loop over cases inside one instead.
- Tests in a module are found when the module is used: a module that the
  program doesn't `use` isn't tested.

## Exercises

1. Add a test to `shapes.kl` for a rectangle with a negative width. What
   should `area` give? Make the test say so, and run it.
2. Write a test that fails on purpose with `assert_eq` on two strings that
   differ only in a trailing space. How does the output show it?
3. Write a test that loops forever and run it with `--timeout 1`. Then run
   the file with `--filter` so that only the other tests run.
4. Put tests in a module of your own and run `klc test` on the program
   that uses it. What are the tests called?
