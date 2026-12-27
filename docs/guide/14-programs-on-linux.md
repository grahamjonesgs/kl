# 14. Programs on Linux: arguments, files and exit status

Under Linux (x86_64 on the PC, and the board's Linux) and under macOS (the end of
this chapter) a program lives in an operating system: it has a command line, an
environment, standard input, output and error, files, and an exit status that tells
the shell whether it worked. klc's library `os` reaches all of them:

```kl args="Ada Grace"
use os;

fn main() {
    let args = os.args();
    for name in args[1..] {
        print("hello, ", name, "\n");
    }
    print(args.len - 1, " names\n");
}
```
```text output
hello, Ada
hello, Grace
2 names
```

`klc run` passes what follows `--` to the program: `klc run hello.kl --
Ada Grace`. After `klc build`, run it as any program: `./hello Ada
Grace`.

The examples in this chapter use [chapter 9](09-option-and-result.md)'s
`Result` and `?` and [chapter 13](13-modules.md)'s modules. `os` is for the
targets with an operating system: on bare metal there is none, and
`use os;` is an error that says so (the UART, `use uart;`, is the
bare-metal way in and out; chapter 18).

## Arguments and the environment

`os.args()` is a `[]const str`: the program's name as it was run, then
one str per argument, as the shell split them. The strs live as long as
the program, so they may be kept anywhere a static str may, even in a
struct's field. `os.getenv(name)` gives a variable of the environment, if
it is set:

```kl args="--verbose data.txt" env="KL_GUIDE_MODE=fast"
use os;

fn main() {
    let args = os.args();
    var verbose = false;
    var files: [dyn]str = [];
    for a in args[1..] {
        if a == "--verbose" {
            verbose = true;
        } else {
            append(&files, a);
        }
    }
    print("verbose: ", verbose, ", files: ", files.len, ", the first: ", files[0], "\n");
    print("mode: ", os.getenv("KL_GUIDE_MODE").unwrap_or("normal"), "\n");
    print("colour: ", os.getenv("KL_GUIDE_COLOUR").unwrap_or("none"), "\n");
}
```
```text output
verbose: true, files: 1, the first: data.txt
mode: fast
colour: none
```

The str `getenv` returns is the environment's, but Kl can't tell that
from its signature: a function with one str parameter returns a view of
it (the one-input rule, chapter 6), so the value is tied to `name` while
it is used, and, coming out of an `Option`, isn't a static str. Copy it
into a String to keep it.

## Exit status

A program that ends normally exits with status 0, the shell's "it
worked". There are three ways to say otherwise:

- `fn main() -> i32` returns the status itself (chapter 4);
- `os.exit(code)` ends the program at once, from anywhere (a status is 0
  to 255: another panics, since the shell would see 256 as 0);
- `fn main() -> Result<(), E>` exits with 1 when it returns an `Err`,
  after printing the error (below).

`os.exit` is the usual way out of a check deep inside the program. Its
type is `fn(i64) -> !`: `!` means it never returns, so the compiler knows
that nothing after a call of it runs, and the call fits wherever a value
of any type is wanted:

```kl exit=2
use os;

fn port(args: []const str) -> str {
    if args.len < 2 {
        os.eprint("usage: ", args[0], " PORT\n");
        os.exit(2);
    }
    args[1]
}

fn main() {
    defer print("this isn't printed\n");
    print("starting\n");
    let p = port(os.args());
    print("port ", p, "\n");
}
```
```text output
starting
```
```text stderr
usage:
 PORT
```

`os.exit` writes out what `print` holds back first (and `--leak-check`
still reports), but deferred statements don't run, neither in the
function that calls it nor in its callers, and nothing is dropped: as C's
`exit`, it ends the process where it is. Leave through `return` (or main's
result) when a `defer` or a drop must run.

Your own functions can be `-> !` too. Their body must never finish: it
ends in a call of another such function, a `panic`, or a `loop` without
`break`.

## Standard error

`print` writes to standard output; `os.eprint(...)` takes the same values
and writes them to standard error, where messages for the person at the
terminal go (a pipe or a file then gets only the output). The two stay in
order even when both go to one place (`2>&1`): `print` keeps its text in
a buffer, and `os.eprint` writes that out first. `print` and `os.eprint`
are both built in: `os.eprint` needs `use os;` and can't be a function
value.

## Standard input

`os.read_line(&line)` reads the next line of standard input into a
String, replacing what it held, without the line's end: "\n" or "\r\n"
(a file written on Windows reads the same). It returns false at the end
of the input, which a last line without "\n" doesn't stop, and also if
the input can't be read, leaving the String empty. This is `wc`,
the line, word and byte counter, for its input:

```kl
use os;
use text;

fn main() {
    var line: String = [];
    var lines = 0;
    var words = 0;
    var bytes = 0;
    while os.read_line(&line) {
        lines += 1;
        bytes += line.len + 1;
        var split = text.Split.new(' ');
        while let Some(_) = split.next_word(line) {
            words += 1;
        }
    }
    print(lines, " lines, ", words, " words, ", bytes, " bytes\n");
}
```
```text input
the quick brown fox
jumps over
  the lazy dog
```
```text output
3 lines, 9 words, 46 bytes
```

(It counts one byte per line's end, as if each ended in "\n".)
`os.read_all()` returns all the input that is left as a String (an owner,
dropped like any), for a program that wants it whole. Both write out what `print`
holds back before they wait, so a prompt shows up first:

```kl fragment
print("your name? ");
var name: String = [];
os.read_line(&name);
```

In the terminal of VS Code's "Kl: Run" (and "Run on board", through
`ssh -t`) you type the input. A program with nothing to read sees the end
of the input at once.

## Errors: `os.Error`

Everything that asks the operating system for something can fail: a file
isn't there, or may not be read. Those functions return a `Result` whose
error is an `os.Error`, C's `errno` underneath:

- `e.code()`, the number (2 for "no such file", 13 for "permission
  denied");
- `e.message()`, a str that says it ("No such file or directory");
- `e.kind()`, an `os.ErrorKind` to `match`: `NotFound`,
  `PermissionDenied`, `AlreadyExists` or `Other`.

```kl
use os;

fn main() {
    match os.read_file("/no/such/settings.conf") {
        Ok(text) => {
            print(text.len, " bytes\n");
        }
        Err(e) => match e.kind() {
            os.ErrorKind.NotFound => print("no settings, using the defaults\n"),
            _ => print("can't read the settings: ", e.message(), "\n"),
        },
    }
}
```
```text output
no settings, using the defaults
```

## `main` returning a `Result`

Where an error should just stop the program, let `main` return
`Result<(), E>` and use `?`: on an `Err`, main prints `error: ` and the
error on standard error, and the program exits with status 1. `()` is
the unit type, the type of a function that returns nothing; `Ok(())` is
"done, and nothing to give back" (chapter 9).

```kl exit=1
use os;

fn main() -> Result<(), os.Error> {
    print("loading\n");
    let text = os.read_file("/no/such/settings.conf")?;
    print(text.len, " bytes\n");
    Ok(())
}
```
```text output
loading
```
```text stderr
error: No such file or directory
```

The error printed is an `os.Error`'s message, and any other error as
`print` prints it: a C-like enum's variant name (as `text.ParseError`'s
`Bad`), a str or String as it is (an owner such as a String is dropped
after), a struct with its fields:

```kl exit=1
struct BadLine { line: i64, why: str }

fn check(lines: []const str) -> Result<(), BadLine> {
    for i in 0..lines.len {
        if lines[i].len == 0 {
            return Err(BadLine { line: i + 1, why: "empty" });
        }
    }
    Ok(())
}

fn main() -> Result<(), BadLine> {
    let lines: [3]str = ["a", "", "c"];
    check(lines[..])
}
```
```text stderr
error: BadLine { line: 2, why: "empty" }
```

`print` and `format` show an `os.Error` as its message too, as do
`expect` and `unwrap` when they panic on one (`reading the config: No such
file or directory`); inside another value it is `os.Error("No such file
or directory")`, so it can be told from a string:

```kl
use os;

fn main() {
    let e = os.open("/no/such/file").unwrap_err();
    print(e, "\n");
    print(Some(e), " ", e.kind(), "\n");
}
```
```text output
No such file or directory
Some(os.Error("No such file or directory")) NotFound
```

Its message says what
went wrong but not with what, so a program with several files to read can
do better by saying which itself.

## Files

`os.open(path)` opens a file to read, `os.create(path)` one to write
(created, or emptied if it is there) and `os.append_to(path)` one to
write at its end (created if it isn't there). Each gives an `os.File`,
with these methods:

| Method | What it does |
|---|---|
| `f.read_line(&line)` | the next line, as `os.read_line`: `Ok(true)`, or `Ok(false)` at the end |
| `f.read(buf)` | reads into `buf` (a `[]u8`) what is there, up to its length: `Ok(n)`, with 0 at the end |
| `f.write(bytes)` | writes all of `bytes`: a `[]const u8`, or a str or String (a str is bytes) |
| `f.close()` | closes it |

A File owns its open file, as a String owns its memory (chapter 6): it
moves, and `f.close()` takes it, so a closed File can't be used, and
neither can a File that moved away. The compiler checks it:

```kl fail
use os;

fn main() -> Result<(), os.Error> {
    let f = os.create("notes.txt")?;
    f.write("first\n")?;
    f.close()?;
    f.write("second\n")?;
    Ok(())
}
```
```text error
`f` is borrowed here after it was moved
`f` is moved here
`f` is an os.File, which owns an open file
```

`clone` of a File is refused too: the copy would close the same file
again. Close every File you open: an `os.File` has no `Drop` yet, so
dropping one doesn't close it. `defer f.close();` right after the open
does it on every way out (a `defer` ignores the result). `--leak-check`
reports files left open at exit.

What `take(&f)` leaves behind, and what `alloc` makes, is the empty File:
a closed one (its `open` field is false). Each of its methods, `close`
too, gives an `Err` ("Bad file descriptor"); only `os.open`, `os.create`
and `os.append_to` open a file. A path with a NUL byte in it is refused
(EINVAL), since C would read the path only up to that byte.

This is a small `grep`: the lines of a file that contain a word, with
their numbers. The file is a test's data file here; `{dir}` is where it
is.

```text file=poem.txt
The rain in Spain
stays mainly
in the plain,
or so they say.
```

```kl args="ain {dir}/poem.txt"
use os;
use text;

fn main() -> Result<(), os.Error> {
    let args = os.args();
    if args.len != 3 {
        os.eprint("usage: grep WORD FILE\n");
        os.exit(2);
    }
    var f = os.open(args[2])?;
    defer f.close();
    var line: String = [];
    var n = 0;
    while f.read_line(&line)? {
        n += 1;
        if text.contains(line, args[1]) {
            print(n, ": ", line, "\n");
        }
    }
    Ok(())
}
```
```text output
1: The rain in Spain
2: stays mainly
3: in the plain,
```

For a whole file there are shortcuts: `os.read_file(path)` returns its
contents as a String, and `os.write_file(path, bytes)` makes a file hold
them. `os.remove(path)` deletes a file and `os.exists(path)` says whether
there is one. Here a program keeps a small log, then reads it back (in
the directory named by its argument: the tests give each run an empty
one, `{scratch}`):

```kl args="{scratch}"
use os;

fn main() -> Result<(), os.Error> {
    var path: String = [];
    append(&path, os.args()[1], "/log.txt");
    os.write_file(path, "started\n")?;
    let log = os.append_to(path)?;
    for i in 1..=3 {
        var entry: String = [];
        append(&entry, "step ", i, "\n");
        log.write(entry)?;
    }
    log.close()?;
    let all = os.read_file(path)?;
    print(all);
    os.remove(path)?;
    print("still there: ", os.exists(path), "\n");
    Ok(())
}
```
```text output
started
step 1
step 2
step 3
still there: false
```

`f.read(buf)` reads a piece at a time, into memory you give it, which
suits big files and bytes that aren't text. It may give fewer bytes than
`buf` holds (a pipe gives what has arrived), so loop until it gives 0.
`bytes as str` views bytes as a str, to print or compare them:

```kl fragment
var buf: [4096]u8 = [0; 4096];
loop {
    let n = f.read(buf[..])?;
    if n == 0 {
        break;
    }
    print(buf[..n as i64] as str);
}
```

## A settings file

Putting it together: a program that reads `key = value` lines from a file
named on its command line, skipping blank lines and `#` comments, with
its own error type for what isn't the system's fault.

```text file=settings.conf
# the demo's settings
name = demo
speed = 40

level = 3
```

```kl args="{dir}/settings.conf"
use os;
use text;

struct Settings {
    name: String,
    speed: i64,
    level: i64,
}

// What went wrong: the file, or a line in it. main prints the name.
enum Problem { NoFile, Unreadable, BadLine, BadNumber, UnknownKey }

fn number(s: str) -> Result<i64, Problem> {
    match text.parse_int(s) {
        Ok(n) => Ok(n),
        Err(_) => Err(Problem.BadNumber),
    }
}

fn load(path: str) -> Result<Settings, Problem> {
    let all = match os.read_file(path) {
        Ok(s) => s,
        Err(e) => match e.kind() {
            os.ErrorKind.NotFound => return Err(Problem.NoFile),
            _ => return Err(Problem.Unreadable),
        },
    };
    var s = Settings { name: [], speed: 10, level: 1 };
    var lines = text.Split.new('\n');
    while let Some(raw) = lines.next(all) {
        let line = text.trim(raw);
        if line.len == 0 || line[0] == '#' {
            continue;
        }
        let Some(eq) = text.find_char(line, '=') else {
            return Err(Problem.BadLine);
        };
        let key = text.trim(line[..eq]);
        let value = text.trim(line[eq + 1..]);
        if key == "name" {
            append(&s.name, value);
        } else if key == "speed" || key == "level" {
            let n = number(value)?;
            if key == "speed" { s.speed = n; } else { s.level = n; }
        } else {
            return Err(Problem.UnknownKey);
        }
    }
    Ok(s)
}

fn main() -> Result<(), Problem> {
    let args = os.args();
    if args.len != 2 {
        os.eprint("usage: settings FILE\n");
        os.exit(2);
    }
    let s = load(args[1])?;
    print(s.name, ": speed ", s.speed, ", level ", s.level, "\n");
    Ok(())
}
```
```text output
demo: speed 40, level 3
```

`load` passes a `Problem` on with `?` and turns an `os.Error` into one with
a `match` on its kind (a `From<os.Error> for Problem` would let `?` do it).

## Time

`os.now_ms()` reads a clock in milliseconds that only goes forward (the
difference of two readings is the time between them), and
`os.sleep_ms(ms)` waits. Under Linux they don't need the board's timer
(chapter 19), and they work the same on the PC:

```kl
use os;

fn main() {
    let start = os.now_ms();
    os.sleep_ms(25);
    let took = os.now_ms() - start;
    print("slept at least 25 ms: ", took >= 25, "\n");
}
```
```text output
slept at least 25 ms: true
```

A sleep lasts its whole time even when an `every` handler's timer
interrupts it. `wait 25 ms;` (chapter 17) does the same in every program,
bare metal too, and needs no `use`.

## What `os` doesn't do (yet)

- No directories (listing, making), no file information (size, times),
  no seeking: a File is read or written from the start (or the end, with
  `append_to`), and is for reading or for writing, not both.
- Standard output is `print`'s: there is no File for it, so bytes that
  aren't text go to a file.
- No processes, signals, sockets or terminal settings.
- An `os.Error` is only the errno: to say which file failed, say it
  yourself.
- Under the `os` functions is the C library, through `extern fn`
  (chapter 16): what `os` lacks, a program can declare and call itself,
  in `unsafe`.

## On a Mac

klc also runs on a Mac with Apple silicon (README.md, "klc on a Mac", says how
to build it there), and `klc run` and `klc test` make programs for that Mac,
the target `arm64-macos`. `klc build` makes one with the target named:

```sh
klc run hello.kl                              # for this Mac, and run
klc build hello.kl -o hello --target arm64-macos
klc build hello.kl -o hello                   # for the board's Linux, as on the PC
```

This chapter holds there as it stands, and so does `every` (chapter 19). What
to know:

- **Error and signal numbers are Linux's**, on a Mac too: a missing file is
  error 2 and a refused permission 13, so a program that compares numbers
  works on both. An error that Linux doesn't have is 1000 plus macOS's number.
- **C code sees macOS's own.** An `extern fn` called directly (chapter 16) gets
  Apple's C library, with its constants and struct layouts.
- **Hardware** (chapter 17) goes to the mock, as on the PC: there is no
  `--mmio linux`.
- **A program for `arm64-macos` is linked on a Mac** only. Elsewhere klc
  checks it, and writes its LLVM IR with `--emit-ll`.
- **For the board from a Mac** klc needs the KlaussCPU toolchain, which it
  names when it is missing.
