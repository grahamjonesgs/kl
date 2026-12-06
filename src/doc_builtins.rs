//! The built-ins' reference (milestone G): what `klc doc` shows on its
//! built-ins page, what a doc comment's code span (`print`,
//! `Option.unwrap`) links to, and what the language server shows on hover,
//! in completion and in signature help (`lsp`). The descriptions follow the guide's
//! reference chapter (docs/guide/21-reference.md); each is Markdown, and
//! its ```kl blocks are doc tests (`klc test --doc --lib`).

/// One built-in: a function, a method of `Option` or `Result`, an
/// operation, or a type.
pub struct Builtin {
    /// Its group's id (`GROUPS`).
    pub group: &'static str,
    /// Its anchor on the built-ins page.
    pub id: &'static str,
    /// The names a code span may give it (`print`, `Option.unwrap`).
    pub names: &'static [&'static str],
    /// How it is called or written, in Kl's syntax.
    pub sig: &'static str,
    /// What it does: Markdown.
    pub doc: &'static str,
}

/// The groups, in the page's order: id, title, introduction (Markdown).
pub const GROUPS: &[(&str, &str, &str)] = &[
    (
        "printing",
        "Printing and formatting",
        "`print`, `format` and `append` to a String take any values and write each as `print` does: a string at the top level as it is, anything else as it would be written in Kl (`Point { x: 1, y: 2 }`, `[1, 2]`, `Some(3)`, `Shape.Circle(5)`), with the strings inside it quoted. The guide's chapter 5 has the table.",
    ),
    ("checks", "Assertions and panics", "A panic prints `panic at FILE:LINE:COL: MESSAGE` (to stderr, or the UART on bare metal) and ends the program with exit status 101. `klc test` reports a test's panic as its failure."),
    (
        "memory",
        "Memory",
        "The owners (`box T`, `box []T`, `[dyn]T` and `String`) are made by `alloc`, `[]` and `append`, and dropped (freed, with what they own) at the end of their scope; `drop` and `free` give them back earlier, `forget` never; `take`, `swap` and `clone` move and copy them. The guide's chapter 6.",
    ),
    (
        "layout",
        "Memory layout",
        "The size, alignment and field offsets klc gives a type, the same on every target and, for a struct that crosses to C, the same as C's: compile-time integers, usable in constants and array lengths (not in a struct's or enum's own array lengths, which are worked out before the layouts). `#[repr(packed)]`, `#[repr(packed(N))]` and `#[repr(align(N))]` change a struct's layout. The guide's chapter 17.",
    ),
    (
        "atomics",
        "Atomic operations",
        "Read-modify-writes that no interrupt handler (or signal handler under Linux) can come between, on a `shared` integer or bool variable (or an element of a shared array) or through a pointer to one: Rust's names, sequentially consistent unless given one of `atomic.Ordering`'s weaker orderings (lib/atomic.kl). On KlaussCPU each read-modify-write is a call of `__sync_*`, whatever the ordering: musl's LR/SC loops under Linux, klausscpu-runtime's (interrupts off) on bare metal. The guide's chapter 19.",
    ),
    (
        "option",
        "Option",
        "`Option<T>` is a value that may be absent: `Some(x)` or `None`. The variants are written bare, and the type comes from where they are used. An `Option` of an owner is an owner, one of a view a view. The guide's chapter 9.",
    ),
    ("result", "Result", "`Result<T, E>` is a value or an error: `Ok(x)` or `Err(e)`. `?` returns an error to the caller: as it is when the function's error type is the same, else converted with `From` (`impl From<E1> for E2`; the guide's chapter 12). The guide's chapter 9."),
    (
        "strings",
        "Strings, slices and growable arrays",
        "What `str`, `String`, arrays, slices and `[dyn]T` do without a library. `text` has more for strs (trimming, finding, splitting, `parse_int`), and `fmt` numbers padded to a width.",
    ),
    (
        "float",
        "f64",
        "`f64` is IEEE 754 double precision (C's `double`), software floating point on KlaussCPU, which has no FPU (compiler-rt's routines: an add or multiply costs about a hundred instructions). Its methods are Rust's. Those IEEE defines exactly (arithmetic, `sqrt`, `floor`, `ceil`, `round`, `trunc`, `abs`, `min`, `max`, `powi`, the conversions) give the same bits on every target; the C library's (`sin`, `exp`, `ln`, `pow`, ...) may differ in the last bit between glibc, musl and picolibc, and between -O0 and -O2 (LLVM computes a call on constants with the PC's libm). The guide's chapter 2.",
    ),
    (
        "loops",
        "Ranges",
        "A range of integers, `lo..hi` (to before `hi`) or `lo..=hi` (to `hi` itself), is a value of type `Range<T>` or `RangeInclusive<T>` (T the ends' integer type), plain data copied as an integer is. A `for` loop runs over one, also with the loop's own adapters `.rev()` and `.step_by(k)` at its top, in any order and number. A range of integers is also an iterator (milestone I, the guide's chapter 12): `Iterator`'s methods work on it anywhere (`r.next()`, `r.zip(..)`, `let t: i64 = (1..=10).sum();`). Printed as Rust's `Debug` does, `0..10`. The guide's chapter 3.",
    ),
    ("types", "Types", "Kl's built-in types. The guide's chapter 2 and the reference chapter's table."),
    (
        "bounds",
        "The prelude",
        "The traits every file sees (milestone W; lib/prelude.kl): U's eight bounds, now traits (Rust's names), and `Drop`; with `Formatter` and `drop`. A generic item's type parameter may do only what its bounds allow, `fn max<T: PartialOrd + Copy>`, so that every type its callers give works. Which built-in and automatic types have each trait is decided by the operation it stands for, the same code that checks the operation on a type written out; a struct or enum may implement `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Debug`, `Display` and `Drop` itself (`impl Display for Point { ... }`), or derive an order (`#[derive(PartialOrd, Ord)]`), and the operations then use it, inside other values too. Each line of examples below is checked against that code by klc's tests. Where Kl differs from Rust: every type is `Display` (Kl prints any value), `==` on a `box T` compares addresses (as on any pointer), `Copy` is structural (a type that owns no memory and has no `Drop` copies), and a value whose bytes are all zero isn't given to its `Drop`. The guide's chapters 10 and 11.",
    ),
];

pub const BUILTINS: &[Builtin] = &[
    // ---- printing --------------------------------------------------------
    Builtin {
        group: "printing",
        id: "fn.print",
        names: &["print"],
        sig: "fn print(values...)",
        doc: "Writes each value in turn, with no separator and no newline: standard output under Linux, the UART on bare metal. A string at the top level is written as it is; any other value as it would be written in Kl, strings inside it quoted. It allocates nothing, so handlers may print.

```kl
struct Point { x: i64, y: i64 }

fn main() {
    let p = Point { x: 1, y: 2 };
    print(\"p = \", p, \", sum \", p.x + p.y, \"\\n\");   // p = Point { x: 1, y: 2 }, sum 3
}
```",
    },
    Builtin {
        group: "printing",
        id: "fn.format",
        names: &["format"],
        sig: "fn format(values...) -> String",
        doc: "A new String holding the values' text, as `print` would write them. It allocates, so it can't be used in a handler. The String is dropped (freed) at the end of its scope.

```kl
let s = format(\"x=\", 42, \" ok=\", true);
assert_eq(s, \"x=42 ok=true\");
```",
    },
    Builtin {
        group: "printing",
        id: "fn.eprint",
        names: &["os.eprint", "eprint"],
        sig: "fn os.eprint(values...)",
        doc: "Writes the values as `print` does, to standard error. What `print` has buffered is written first, so the two keep their order. Linux only, with `use os;`.",
    },
    Builtin {
        group: "printing",
        id: "fn.append.String",
        names: &[],
        sig: "fn append(s: *String, values...)",
        doc: "Appends the values' text to a String, as `print` would write them (integers in decimal, strings as they are). The String grows as needed. For a `[dyn]T`, `append` adds elements instead (below).

```kl
var s: String = [];
append(&s, \"temperature \", 21, \" C\");
assert_eq(s, \"temperature 21 C\");
```",
    },
    // ---- checks ----------------------------------------------------------
    Builtin {
        group: "checks",
        id: "fn.assert",
        names: &["assert"],
        sig: "fn assert(condition: bool)\nfn assert(condition: bool, message: str)",
        doc: "Panics if `condition` is false: with `assertion failed: CONDITION` (the condition as written in the source), or with `message` when one is given.",
    },
    Builtin {
        group: "checks",
        id: "fn.assert_eq",
        names: &["assert_eq"],
        sig: "fn assert_eq(left: T, right: T)",
        doc: "Panics if `left != right`, printing both values:

```text
assertion failed: left == right
  left: 3
 right: 4
```

Each side is evaluated once and nothing is moved, so owners can be compared and used after.",
    },
    Builtin {
        group: "checks",
        id: "fn.assert_ne",
        names: &["assert_ne"],
        sig: "fn assert_ne(left: T, right: T)",
        doc: "Panics if `left == right`, printing both values (`assertion failed: left != right`).",
    },
    Builtin {
        group: "checks",
        id: "fn.panic",
        names: &["panic"],
        sig: "fn panic(message: str) -> !",
        doc: "Stops the program: prints `panic at FILE:LINE:COL: message` and exits with status 101. `message` is a str or a String. Bounds checks, `unwrap` and the assertions panic the same way.",
    },
    // ---- memory ----------------------------------------------------------
    Builtin {
        group: "memory",
        id: "fn.alloc",
        names: &["alloc"],
        sig: "fn alloc(T) -> box T\nfn alloc([]T, n: i64) -> box []T",
        doc: "Zeroed memory on the heap: one `T`, owned by a `box T`, or `n` elements, owned by a `box []T`. The first argument is a type. It is dropped (freed) at the end of its scope; `free` or `drop` gives it back earlier. Of a type with a `Drop`, the new value is all zero, which its `Drop` is never given: it runs once a field holds something not zero (no warning says so, nor does a checked build).

```kl
struct Point { x: i64, y: i64 }

fn main() {
    var p = alloc(Point);
    p.x = 3;
    var xs = alloc([]u8, 4);
    xs[0] = 7;
    print(p.x + xs[0] as i64, \"\\n\");
}
```",
    },
    Builtin {
        group: "memory",
        id: "kw.box",
        names: &["box"],
        sig: "box e",
        doc: "Puts the value of `e` on the heap: `box e` is a `box T` for `e: T` (milestone Y). `e` is evaluated first, then the block allocated, so `box f()?` leaks nothing. Where a `box dyn Trait` is expected, the `box T` becomes one (a trait object); a closure under `box` takes its parameter types from an expected `box dyn Fn(..)`. What a `box` holds is never a view (a static `str` aside). Heap use: not in an interrupt or `every` handler.

```kl
trait Shape {
    fn area(self) -> i64;
}

struct Sq {
    s: i64,
}

impl Shape for Sq {
    fn area(self) -> i64 {
        self.s * self.s
    }
}

fn main() {
    let b: box dyn Shape = box Sq { s: 3 };
    let n = box 5;
    print(b.area() + *n, \"\\n\");
}
```",
    },
    Builtin {
        group: "memory",
        id: "fn.free",
        names: &["free"],
        sig: "fn free(x: box T | box []T | [dyn]T | String)",
        doc: "Frees an owner early: a `box T`, a `box []T`, a `[dyn]T` array or a String (whose `free` of the empty value, `null` or `[]`, does nothing). Shallow: what a box's value owns isn't freed (`drop` frees it all). The owner is moved into `free`, so it can't be used after, and isn't dropped where its scope ends. Only memory from Kl's heap: memory from C goes back with `c.free`.",
    },
    Builtin {
        group: "memory",
        id: "fn.append",
        names: &["append"],
        sig: "fn append(xs: *[dyn]T, values: T...)\nfn append(s: *String, values...)",
        doc: "Adds elements at the end of a `[dyn]T` array, growing it (the capacity starts at 4 and doubles), or the text of any values to a String. It takes a pointer, so a function can append to its caller's array.

```kl
var xs: [dyn]i64 = [];
append(&xs, 1, 2, 3);
assert_eq(xs.len, 3);
assert_eq(xs[2], 3);
```",
    },
    Builtin {
        group: "memory",
        id: "fn.take",
        names: &["take"],
        sig: "fn take(p: *T) -> T",
        doc: "Moves the value out of the place `p` points to and leaves that type's empty value there (`null`, `[]`, 0), so an owner can be taken out of a struct or a global. `free(take(&s))` empties a String.",
    },
    Builtin {
        group: "memory",
        id: "fn.swap",
        names: &["swap"],
        sig: "fn swap(a: *T, b: *T)",
        doc: "Exchanges the values of two places of one type (owners too, without copying what they own).",
    },
    Builtin {
        group: "memory",
        id: "fn.clone",
        names: &["clone"],
        sig: "fn clone(x: T) -> T",
        doc: "A deep copy of an owner: every owner inside it is copied too, so the copy and the original can be freed separately.",
    },
    Builtin {
        group: "memory",
        id: "field.len",
        names: &["len", ".len", "cap", ".cap"],
        sig: "xs.len: i64\nxs.cap: i64",
        doc: "`len` is the number of elements of an array, slice, `[dyn]T` or `box []T`, or of bytes of a str or String. `cap` is how many elements a `[dyn]T` or String holds before it grows.",
    },
    Builtin {
        group: "memory",
        id: "fn.trigger",
        names: &["trigger", ".trigger()"],
        sig: "Dev.reg.trigger()",
        doc: "Writes a `trigger` register, one where any write acts and the value is ignored (`Seg7.blank.trigger()`).",
    },
    // ---- Option ----------------------------------------------------------
    Builtin {
        group: "option",
        id: "type.Option",
        names: &["Option"],
        sig: "enum Option<T> { Some(T), None }",
        doc: "A value that may be absent. `if let Some(x) = o { ... }`, `match`, `while let` and `let Some(x) = o else { ... };` take it apart; `o?` gives the value or returns `None` from the function at once.

```kl
fn first_even(xs: []const i64) -> Option<i64> {
    for x in xs {
        if x % 2 == 0 {
            return Some(x);
        }
    }
    None
}

fn main() {
    assert_eq(first_even([1, 4, 5][..]), Some(4));
    assert(first_even([1, 3][..]).is_none());
}
```",
    },
    Builtin { group: "option", id: "variant.Option.Some", names: &["Some"], sig: "Some(x: T) -> Option<T>", doc: "An `Option<T>` holding `x`. Its type comes from `x`, or from where it is used." },
    Builtin {
        group: "option",
        id: "variant.Option.None",
        names: &["None"],
        sig: "None: Option<T>",
        doc: "An `Option<T>` holding nothing. Its type comes from where it is used: a declared type, a parameter, a result, the other side of `==`.",
    },
    Builtin { group: "option", id: "method.Option.is_some", names: &["Option.is_some", "is_some"], sig: "fn is_some(self) -> bool", doc: "Is it `Some`?" },
    Builtin { group: "option", id: "method.Option.is_none", names: &["Option.is_none", "is_none"], sig: "fn is_none(self) -> bool", doc: "Is it `None`?" },
    Builtin {
        group: "option",
        id: "method.Option.unwrap",
        names: &["Option.unwrap"],
        sig: "fn unwrap(self: Self) -> T",
        doc: "The value in `Some`. Panics on `None`, with \"called `unwrap` on `None`\", at the call.",
    },
    Builtin {
        group: "option",
        id: "method.Option.expect",
        names: &["Option.expect"],
        sig: "fn expect(self: Self, message: str) -> T",
        doc: "The value in `Some`. Panics on `None` with `message`.",
    },
    Builtin {
        group: "option",
        id: "method.Option.unwrap_or",
        names: &["Option.unwrap_or"],
        sig: "fn unwrap_or(self: Self, default: T) -> T",
        doc: "The value in `Some`, else `default`, which is evaluated only then.

```kl
let none: Option<i64> = None;
assert_eq(none.unwrap_or(7), 7);
assert_eq(Some(3).unwrap_or(7), 3);
```",
    },
    Builtin { group: "option", id: "method.Option.map", names: &["Option.map"], sig: "fn map<U, F: FnOnce(T) -> U>(self: Self, f: F) -> Option<U>", doc: "`Some(f(x))`, or `None` (milestone J-b): `f` runs only on `Some`. Rust's." },
    Builtin { group: "option", id: "method.Option.map_or", names: &["Option.map_or"], sig: "fn map_or<U, F: FnOnce(T) -> U>(self: Self, default: U, f: F) -> U", doc: "`f(x)`, or `default` on `None` (evaluated before, as Rust's)." },
    Builtin { group: "option", id: "method.Option.map_or_else", names: &["Option.map_or_else"], sig: "fn map_or_else<U, D: FnOnce() -> U, F: FnOnce(T) -> U>(self: Self, default: D, f: F) -> U", doc: "`f(x)`, or `default()` on `None`." },
    Builtin { group: "option", id: "method.Option.and_then", names: &["Option.and_then"], sig: "fn and_then<U, F: FnOnce(T) -> Option<U>>(self: Self, f: F) -> Option<U>", doc: "`f(x)`, itself an `Option`, or `None`: a chain of steps that may each give nothing." },
    Builtin { group: "option", id: "method.Option.or_else", names: &["Option.or_else"], sig: "fn or_else<F: FnOnce() -> Option<T>>(self: Self, f: F) -> Option<T>", doc: "`Some(x)` as it is, or `f()` on `None`." },
    Builtin { group: "option", id: "method.Option.unwrap_or_else", names: &["Option.unwrap_or_else"], sig: "fn unwrap_or_else<F: FnOnce() -> T>(self: Self, f: F) -> T", doc: "The value in `Some`, or `f()` on `None`." },
    Builtin { group: "option", id: "method.Option.ok_or", names: &["Option.ok_or"], sig: "fn ok_or<E>(self: Self, err: E) -> Result<T, E>", doc: "`Ok(x)`, or `Err(err)` on `None`." },
    Builtin { group: "option", id: "method.Option.ok_or_else", names: &["Option.ok_or_else"], sig: "fn ok_or_else<E, F: FnOnce() -> E>(self: Self, f: F) -> Result<T, E>", doc: "`Ok(x)`, or `Err(f())` on `None`." },
    Builtin { group: "option", id: "method.Option.filter", names: &["Option.filter"], sig: "fn filter<P: FnOnce(*const T) -> bool>(self: Self, p: P) -> Option<T>", doc: "`Some(x)` if `p(&x)` is `true`, else `None` (`x` dropped)." },
    Builtin { group: "option", id: "method.Option.is_some_and", names: &["Option.is_some_and"], sig: "fn is_some_and<F: FnOnce(T) -> bool>(self: Self, f: F) -> bool", doc: "`f(x)`, or `false` on `None`." },
    Builtin { group: "option", id: "method.Option.is_none_or", names: &["Option.is_none_or"], sig: "fn is_none_or<F: FnOnce(T) -> bool>(self: Self, f: F) -> bool", doc: "`f(x)`, or `true` on `None`." },
    // ---- Result ----------------------------------------------------------
    Builtin {
        group: "result",
        id: "type.Result",
        names: &["Result"],
        sig: "enum Result<T, E> { Ok(T), Err(E) }",
        doc: "A value or an error. `r?` gives the value, or returns the `Err` from the function at once; the function's error type must be the same. `fn main() -> Result<(), E>` prints `error: ` and the error, and exits with status 1, when main returns an `Err`.

```kl
use text;

fn sum(a: str, b: str) -> Result<i64, text.ParseError> {
    Ok(text.parse_int(a)? + text.parse_int(b)?)
}

fn main() {
    assert_eq(sum(\"2\", \"40\"), Ok(42));
    assert_eq(sum(\"2\", \"x\"), Err(text.ParseError.Bad));
}
```",
    },
    Builtin { group: "result", id: "variant.Result.Ok", names: &["Ok"], sig: "Ok(x: T) -> Result<T, E>", doc: "A `Result<T, E>` holding the value `x`. Its type comes from where it is used." },
    Builtin { group: "result", id: "variant.Result.Err", names: &["Err"], sig: "Err(e: E) -> Result<T, E>", doc: "A `Result<T, E>` holding the error `e`. Its type comes from where it is used." },
    Builtin { group: "result", id: "method.Result.is_ok", names: &["Result.is_ok", "is_ok"], sig: "fn is_ok(self) -> bool", doc: "Is it `Ok`?" },
    Builtin { group: "result", id: "method.Result.is_err", names: &["Result.is_err", "is_err"], sig: "fn is_err(self) -> bool", doc: "Is it `Err`?" },
    Builtin {
        group: "result",
        id: "method.Result.unwrap",
        names: &["Result.unwrap"],
        sig: "fn unwrap(self: Self) -> T",
        doc: "The value in `Ok`. Panics on `Err`, with \"called `unwrap` on an `Err` value: \" and the error, at the call.",
    },
    Builtin {
        group: "result",
        id: "method.Result.unwrap_err",
        names: &["Result.unwrap_err", "unwrap_err"],
        sig: "fn unwrap_err(self: Self) -> E",
        doc: "The error in `Err`. Panics on `Ok`.",
    },
    Builtin {
        group: "result",
        id: "method.Result.expect",
        names: &["Result.expect"],
        sig: "fn expect(self: Self, message: str) -> T",
        doc: "The value in `Ok`. Panics on `Err` with `message`, \": \" and the error.",
    },
    Builtin {
        group: "result",
        id: "method.Result.unwrap_or",
        names: &["Result.unwrap_or"],
        sig: "fn unwrap_or(self: Self, default: T) -> T",
        doc: "The value in `Ok`, else `default`, which is evaluated only then.",
    },
    Builtin { group: "result", id: "method.Result.map", names: &["Result.map"], sig: "fn map<U, F: FnOnce(T) -> U>(self: Self, f: F) -> Result<U, E>", doc: "`Ok(f(x))`, or the `Err` as it is (milestone J-b): `f` runs only on `Ok`. Rust's." },
    Builtin { group: "result", id: "method.Result.map_err", names: &["Result.map_err"], sig: "fn map_err<G, F: FnOnce(E) -> G>(self: Self, f: F) -> Result<T, G>", doc: "The `Ok` as it is, or `Err(f(e))`: an error converted, where `?` with `From` doesn't fit." },
    Builtin { group: "result", id: "method.Result.map_or", names: &["Result.map_or"], sig: "fn map_or<U, F: FnOnce(T) -> U>(self: Self, default: U, f: F) -> U", doc: "`f(x)`, or `default` on an `Err` (evaluated before)." },
    Builtin { group: "result", id: "method.Result.map_or_else", names: &["Result.map_or_else"], sig: "fn map_or_else<U, D: FnOnce(E) -> U, F: FnOnce(T) -> U>(self: Self, default: D, f: F) -> U", doc: "`f(x)`, or `default(e)` on an `Err`." },
    Builtin { group: "result", id: "method.Result.and_then", names: &["Result.and_then"], sig: "fn and_then<U, F: FnOnce(T) -> Result<U, E>>(self: Self, f: F) -> Result<U, E>", doc: "`f(x)`, itself a `Result` with the same error type, or the `Err` as it is." },
    Builtin { group: "result", id: "method.Result.or_else", names: &["Result.or_else"], sig: "fn or_else<G, F: FnOnce(E) -> Result<T, G>>(self: Self, f: F) -> Result<T, G>", doc: "The `Ok` as it is, or `f(e)`." },
    Builtin { group: "result", id: "method.Result.unwrap_or_else", names: &["Result.unwrap_or_else"], sig: "fn unwrap_or_else<F: FnOnce(E) -> T>(self: Self, f: F) -> T", doc: "The value in `Ok`, or `f(e)` on an `Err`." },
    Builtin { group: "result", id: "method.Result.is_ok_and", names: &["Result.is_ok_and"], sig: "fn is_ok_and<F: FnOnce(T) -> bool>(self: Self, f: F) -> bool", doc: "`f(x)`, or `false` on an `Err`." },
    Builtin { group: "result", id: "method.Result.is_err_and", names: &["Result.is_err_and"], sig: "fn is_err_and<F: FnOnce(E) -> bool>(self: Self, f: F) -> bool", doc: "`f(e)`, or `false` on an `Ok`." },
    Builtin { group: "result", id: "method.Result.ok", names: &["Result.ok"], sig: "fn ok(self: Self) -> Option<T>", doc: "`Some(x)`, or `None` on an `Err` (the error dropped)." },
    Builtin { group: "result", id: "method.Result.err", names: &["Result.err"], sig: "fn err(self: Self) -> Option<E>", doc: "`Some(e)`, or `None` on an `Ok` (the value dropped)." },
    // ---- strings and arrays ------------------------------------------------
    Builtin {
        group: "strings",
        id: "fn.into_iter",
        names: &["into_iter"],
        sig: "v.into_iter()",
        doc: "An iterator over a `[dyn]T` or a `box []T` that takes it (milestone I): lib/iter.kl's `iter.IntoIter<T>` or `iter.BoxIter<T>`, which gives the elements by value, in order, owners too (`for s in words.into_iter()` gets each String); what it hasn't given is dropped with it. It reaches every adapter and consumer: `v.into_iter().enumerate()`, `let t: i64 = v.into_iter().sum();`. Found after every trait's method of the type (a program's own `into_iter` comes first). `String` and arrays have none.",
    },
    // Milestone LT2 (plan §38.29.4): the borrowing iterators, found after
    // every trait's method of the type.
    Builtin { group: "strings", id: "fn.iter", names: &["iter"], sig: "xs.iter() -> iter.Iter<T>", doc: "Views of a sequence's elements, front to back (milestone LT2): a `[dyn]T`, an array, a `[]T`, a `[]const T` or a `box []T`, lent read-only while the iterator and its items live. Each item is a `*const T`: `let t: i64 = v.iter().map(|x| *x * 2).sum();`, `for x in v.iter() { .. }`. It reaches klc's adapters and consumers (`filter`, `zip`, `rev`, `collect` into a `[dyn]*const T`, ...), not yet a program's own generic code. An element that holds views must be a view struct (or an owner of them), or a static `str`. Found after every trait's method of the type (a program's own `iter` comes first)." },
    Builtin { group: "strings", id: "fn.iter_mut", names: &["iter_mut"], sig: "xs.iter_mut() -> iter.IterMut<T>", doc: "Writable views of a writable sequence's elements, front to back (milestone LT2): `for x in v.iter_mut() { *x += 1; }`. In concrete code only (a `for` loop, `next`): not through an adapter yet, and not over elements that hold views." },
    Builtin { group: "strings", id: "fn.bytes", names: &["bytes"], sig: "s.bytes() -> iter.Bytes", doc: "The bytes of a `str` or `String`, front to back, as `u8`s (milestone LT2): `s.bytes().filter(|b| *b == ' ').count()`. The text is lent read-only while the iterator lives." },
    Builtin { group: "strings", id: "fn.copied", names: &["copied"], sig: "it.copied() -> iter.Copied<I, T>, it: Iterator<Item = *const T>, T: Copy", doc: "The values an iterator's items view, copied (milestone LT2): `v.iter().copied().max()`. A built-in method of iterators of `*const T` (found after every trait's method)." },
    Builtin { group: "strings", id: "fn.cloned", names: &["cloned"], sig: "it.cloned() -> iter.Cloned<I, T>, it: Iterator<Item = *const T>, T: Clone", doc: "Clones of the values an iterator's items view (milestone LT2): `v.iter().cloned().collect()` of Strings. A built-in method of iterators of `*const T`." },
    Builtin { group: "strings", id: "fn.sort", names: &["sort", "sort_unstable"], sig: "xs.sort()   (also xs.sort_unstable())", doc: "Sorts what a writable slice views, in place, smallest first (milestone J-b): a `var` array, a `[]T`, a `[dyn]T` or a `box []T`, whose elements are `Ord`. Stable (equal elements keep their order) and allocation-free: Go's `sort.Stable` (insertion sorts of blocks of 20, then merges by rotation), O(n log n) comparisons and O(n log² n) swaps; it only swaps elements, so it sorts owners and works in interrupt handlers and on bare metal. `str` elements too. `sort_unstable` is the same sort. Found after every trait's method of the type." },
    Builtin { group: "strings", id: "fn.sort_by", names: &["sort_by", "sort_unstable_by"], sig: "xs.sort_by(f: FnMut(*const T, *const T) -> cmp.Ordering)   (also sort_unstable_by)", doc: "`sort` by a comparison: `f(&a, &b)` gives `Less` when `a` goes before `b`. `f` is only called, so it may hold views (`|a, b| tbl[*a].cmp(&tbl[*b])`)." },
    Builtin { group: "strings", id: "fn.sort_by_key", names: &["sort_by_key", "sort_unstable_by_key"], sig: "xs.sort_by_key(f: FnMut(*const T) -> K)   (also sort_unstable_by_key), K: Ord", doc: "`sort` by a key, computed at each comparison (as Rust's): `words.sort_by_key(|w| w.len)`." },
    Builtin { group: "strings", id: "fn.retain", names: &["retain"], sig: "v.retain(f: FnMut(*const T) -> bool)", doc: "Keeps the elements of a `[dyn]T` that `f` says `true` of, in their order, dropping each other one as `f` says `false` of it; in place, no heap (milestone J-b). Rust's `Vec::retain`." },
    // Milestone E (plan §35.4): the growable vector's methods, Rust's
    // `Vec`'s, found after every trait's method of the type.
    Builtin { group: "strings", id: "fn.push", names: &["push"], sig: "v.push(x: T)", doc: "Adds `x` at the end of a `[dyn]T` (milestone E): `append(&v, x)` exactly, one value (`append` adds several). Rust's `Vec::push`." },
    Builtin { group: "strings", id: "fn.pop", names: &["pop"], sig: "v.pop() -> Option<T>", doc: "Takes the last element out of a `[dyn]T`, `None` if it is empty (milestone E). Not on a `[dyn]str` (klc's library moves elements as a type parameter): `let s = v[v.len - 1]; v.truncate(v.len - 1);`." },
    Builtin { group: "strings", id: "fn.insert", names: &["insert"], sig: "v.insert(i: i64, x: T)", doc: "Puts `x` at index `i` of a `[dyn]T`, the elements from `i` on moving up one (milestone E); panics unless `0 <= i <= v.len` (Rust's message, at the call), after the arguments run. O(n) swaps." },
    Builtin { group: "strings", id: "fn.remove", names: &["remove"], sig: "v.remove(i: i64) -> T", doc: "Takes `v[i]` out of a `[dyn]T`, the elements after it moving down one (milestone E); panics unless `0 <= i < v.len`. Not on a `[dyn]str`." },
    Builtin { group: "strings", id: "fn.swap_remove", names: &["swap_remove"], sig: "v.swap_remove(i: i64) -> T", doc: "Takes `v[i]` out of a `[dyn]T`, the last element put in its place (milestone E): O(1), the order not kept; panics unless `0 <= i < v.len`. Not on a `[dyn]str`." },
    Builtin { group: "strings", id: "fn.truncate", names: &["truncate"], sig: "v.truncate(n: i64)", doc: "Drops the elements of a `[dyn]T` from index `n` on, in index order (milestone E); nothing if `n >= v.len`, all if `n <= 0`. Its capacity stays." },
    Builtin { group: "strings", id: "fn.clear", names: &["clear"], sig: "v.clear()", doc: "Drops every element of a `[dyn]T`, in index order (milestone E): `v.truncate(0)`. Its capacity stays." },
    Builtin { group: "strings", id: "fn.extend", names: &["extend"], sig: "v.extend(it: I), I: Iterator<Item = T>", doc: "Appends each of an iterator's values to a `[dyn]T`, in order (milestone E): `v.extend(w.into_iter())`, `v.extend((0..3).map(|x| x * x))`. Rust's `Extend::extend` (Kl has no `Extend` trait)." },
    Builtin { group: "strings", id: "fn.extend_from_slice", names: &["extend_from_slice"], sig: "v.extend_from_slice(xs: []const T), T: Clone", doc: "Appends a clone of each of `xs`'s elements to a `[dyn]T`, in order (milestone E). Not on a `[dyn]str`." },
    Builtin { group: "strings", id: "fn.reserve", names: &["reserve"], sig: "v.reserve(n: i64)", doc: "Makes room in a `[dyn]T` for at least `n` more elements, so that appending them doesn't grow it again (milestone E): `append`'s own growth, its capacity rounded up as `append` rounds it; nothing if `n <= 0` or there is room. `var v: [dyn]T = []; v.reserve(n);` is Rust's `Vec::with_capacity(n)`." },
    Builtin { group: "strings", id: "fn.unzip", names: &["unzip"], sig: "it.unzip() -> ([dyn]A, [dyn]B), it: Iterator<Item = (A, B)>", doc: "The halves of an iterator's pairs, each in a `[dyn]`, in order (milestone E): `let (ks, vs) = pairs.into_iter().unzip();`. A built-in method of iterators (found after every trait's method), as Rust's needs `where Self: Iterator<Item = (A, B)>`." },
    Builtin {
        group: "strings",
        id: "op.index",
        names: &[],
        sig: "xs[i]",
        doc: "Element `i` of an array, slice, `[dyn]T` or `box []T`, or byte `i` (a `u8`) of a str or String. Checked against the length: an index out of range panics. An element can be assigned where the place is writable.",
    },
    Builtin {
        group: "strings",
        id: "op.slice",
        names: &[],
        sig: "xs[a..b]   xs[a..]   xs[..b]   xs[..]   xs[a..=b]",
        doc: "A view of elements `a` to `b - 1` (`a..=b`: to `b`): a `[]T` of an array or `[dyn]T`, a `[]const T` of read-only data, a str of a str or String. It views the same memory, so while it is used, that can't be freed, grown or written by anything else (the guide's chapter 6).

```kl
let s = \"hello, world\";
assert_eq(s[7..], \"world\");
assert_eq(s[..5], \"hello\");
assert_eq(s[1..=2], \"el\");
```",
    },
    Builtin {
        group: "strings",
        id: "op.eq",
        names: &["=="],
        sig: "a == b   a != b",
        doc: "Compares by content: strings byte by byte (a String with a str too), arrays, slices and `[dyn]` arrays element by element, structs field by field, tagged unions, `Option` and `Result` by variant and values. Pointers and function values compare by address.",
    },
    Builtin {
        group: "strings",
        id: "op.for",
        names: &[],
        sig: "for x in xs { ... }",
        doc: "Visits each element of an array, slice or `[dyn]T`, or each byte (a `u8`) of a str or String.",
    },
    Builtin {
        group: "strings",
        id: "op.as_str",
        names: &["as str"],
        sig: "bytes as str",
        doc: "Views a `[]u8` or `[]const u8` as a str, for printing or comparing: the same bytes, borrowed (read-only) as the slice was. A str goes wherever a `[]const u8` is expected without a conversion.",
    },
    Builtin {
        group: "strings",
        id: "op.empty",
        names: &[],
        sig: "var s: String = [];\nvar xs: [dyn]T = [];",
        doc: "The empty String or `[dyn]` array, which allocates nothing until something is appended. A String or `[dyn]T` lends a str or `[]T` view where one is expected, so `text.trim(s)` takes a String.",
    },
    // ---- loops (milestone Q) ---------------------------------------------
    Builtin {
        group: "loops",
        id: "method.range.rev",
        names: &["rev", "range.rev"],
        sig: "for i in (lo..hi).rev() { ... }\nfor i in r.rev() { ... }\nlet b = (lo..hi).rev();",
        doc: "The range the other way round: from its last value down to its first. `(0..5).rev()` gives 4, 3, 2, 1, 0. At a `for` loop's top (on a range in parentheses or a range value, `r.rev()`) it is the range loop's own adapter (this one); anywhere else (milestone E) it is `DoubleEndedIterator.rev`, which makes an `iter.Rev` (`let b: [dyn]i64 = (0..5).rev().collect();`).

```kl
var sum = 0;
for i in (1..=4).rev() {
    sum = sum * 10 + i;
}
assert_eq(sum, 4321);
```",
    },
    Builtin {
        group: "loops",
        id: "method.range.step_by",
        names: &["step_by", "range.step_by"],
        sig: "for i in (lo..hi).step_by(k) { ... }\nfor i in r.step_by(k) { ... }",
        doc: "Every k-th value of the range, starting with its first: `(0..10).step_by(3)` gives 0, 3, 6, 9. A step of 0 (or below) panics. The values never pass the range's end, even near an integer type's limits: `(250..=255).step_by(2)` on a u8 gives 250, 252, 254. After `.rev()` it steps down from the last value. At a `for` loop's top it is the range loop's own adapter (this one); anywhere else it is `Iterator.step_by`, which makes an `iter.StepBy` (`let z = (0..10).step_by(3);`).

```kl
var n = 0;
for i in (0..10).step_by(3) {
    n += i;
}
assert_eq(n, 18);
```",
    },
    // ---- range values (milestone Q2) --------------------------------------
    Builtin {
        group: "loops",
        id: "type.Range",
        names: &["Range", "Range<T>"],
        sig: "struct Range<T> { start: T, end: T }",
        doc: "The values of `a..b`: from `start` up to before `end`, T an integer type (the ends' type: a literal takes the other end's, else i64). Its fields `start` and `end` are read and written as a struct's. Plain data: copied, never moved, so `for i in r` leaves `r` as it was. `==` compares both ends; `print` writes `0..10`. Not across C.

```kl
var r = 2..5;
assert_eq(r.len(), 3);
r.end = 10;
assert(r.contains(9));
assert_eq(format(r), \"2..10\");
```",
    },
    Builtin {
        group: "loops",
        id: "type.RangeInclusive",
        names: &["RangeInclusive", "RangeInclusive<T>"],
        sig: "RangeInclusive<T>",
        doc: "The values of `a..=b`: from its start up to its end, both included, so `0..=u8.MAX` holds every u8. As in Rust its ends are read by the methods `start()` and `end()` (it has no public fields). Plain data, compared with `==` and printed as `0..=10`, as a `Range` is.

```kl
let r = 1..=3;
assert_eq(r.end(), 3);
assert_eq(r.len(), 3);
assert_eq(format(r), \"1..=3\");
```",
    },
    Builtin {
        group: "loops",
        id: "field.Range.start",
        names: &["Range.start", "Range.end"],
        sig: "r.start: T\nr.end: T",
        doc: "A `Range`'s first value and the value it stops before: fields, readable, and assignable in a `var`.",
    },
    Builtin {
        group: "loops",
        id: "method.RangeInclusive.start",
        names: &["RangeInclusive.start"],
        sig: "fn start(self) -> T",
        doc: "A `RangeInclusive`'s first value.",
    },
    Builtin {
        group: "loops",
        id: "method.RangeInclusive.end",
        names: &["RangeInclusive.end"],
        sig: "fn end(self) -> T",
        doc: "A `RangeInclusive`'s last value.",
    },
    Builtin {
        group: "loops",
        id: "method.Range.contains",
        names: &["Range.contains", "RangeInclusive.contains"],
        sig: "fn contains(self, x: T) -> bool",
        doc: "Is `x` in the range: `start <= x && x < end` (`x <= end` for `..=`)?

```kl
let digits = 0..=9;
assert(digits.contains(9));
assert(!(0..9).contains(9));
```",
    },
    Builtin {
        group: "loops",
        id: "method.Range.is_empty",
        names: &["Range.is_empty", "RangeInclusive.is_empty"],
        sig: "fn is_empty(self) -> bool",
        doc: "Has the range no values: `start >= end` (`start > end` for `..=`)?",
    },
    Builtin {
        group: "loops",
        id: "method.Range.len",
        names: &["Range.len", "RangeInclusive.len"],
        sig: "fn len(self) -> u64",
        doc: "How many values the range has, as a u64 whatever T is (0 when empty), worked out without overflow even for `i64.MIN..i64.MAX`. A `RangeInclusive` of every value of a 64-bit type (`0..=u64.MAX`) has 2^64, one more than a u64 holds: its `len()` panics, in every build.

```kl
assert_eq((-3..3).len(), 6);
assert_eq((5..=5).len(), 1);
assert_eq((i8.MIN..=i8.MAX).len(), 256);
```",
    },
    // ---- types -----------------------------------------------------------
    Builtin {
        group: "types",
        id: "type.int",
        names: &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"],
        sig: "i8 i16 i32 i64 u8 u16 u32 u64",
        doc: "Integers, signed and unsigned. Arithmetic wraps; `/` and `%` by zero panic. An integer literal's type comes from its context, else `i64` (never `f64`). `as` converts between them (and from `bool` and C-like enums, and to and from `f64`). `u8.MAX`, `i64.MIN`: each type's limits.",
    },
    Builtin { group: "types", id: "type.bool", names: &["bool"], sig: "bool", doc: "`true` or `false`." },
    Builtin {
        group: "float",
        id: "type.f64",
        names: &["f64"],
        sig: "f64",
        doc: "IEEE 754 double precision. Literals have a `.` or an exponent: `1.5`, `2.0`, `1e-3`, `2.5E10`, `1_000.0`; an integer literal is never an f64 (`2.0`, not `2`). `+ - * / %` (`%` is C's fmod), comparisons by IEEE (NaN equals nothing, not even itself; `0.0 == -0.0`), `as` to and from integers (to an integer: toward zero, saturating, NaN to 0). No `match` on floats, no atomics. `print` writes the shortest text that reads back as the same f64 (`0.1`, `1`, `1e21` in full, `NaN`, `inf`); inside another value it keeps a `.0` and writes an exponent below 1e-4 and from 1e16 (`[1.0, 1e-7]`).\n\n```kl\nfn main() {\n    let volts = 4095.0 * 3.3 / 4096.0;\n    print(volts, \"\\n\");\n    assert_eq((volts * 100.0).round() / 100.0, 3.3);\n    assert(0.1 + 0.2 != 0.3);\n}\n```",
    },
    Builtin { group: "float", id: "method.f64.abs", names: &["f64.abs"], sig: "fn abs(self) -> f64", doc: "The magnitude: the sign bit cleared (`(-0.0).abs()` is `0.0`)." },
    Builtin { group: "float", id: "method.f64.sqrt", names: &["f64.sqrt"], sig: "fn sqrt(self) -> f64", doc: "The square root, correctly rounded; NaN for a negative number (but `(-0.0).sqrt()` is `-0.0`)." },
    Builtin { group: "float", id: "method.f64.floor", names: &["f64.floor"], sig: "fn floor(self) -> f64", doc: "The largest integer not above it." },
    Builtin { group: "float", id: "method.f64.ceil", names: &["f64.ceil"], sig: "fn ceil(self) -> f64", doc: "The smallest integer not below it." },
    Builtin { group: "float", id: "method.f64.round", names: &["f64.round"], sig: "fn round(self) -> f64", doc: "The nearest integer, a half away from zero (`2.5` to `3`, `-2.5` to `-3`)." },
    Builtin { group: "float", id: "method.f64.trunc", names: &["f64.trunc"], sig: "fn trunc(self) -> f64", doc: "The integer part, toward zero." },
    Builtin { group: "float", id: "method.f64.fract", names: &["f64.fract"], sig: "fn fract(self) -> f64", doc: "The fractional part, `x - x.trunc()` (`(-2.75).fract()` is `-0.75`)." },
    Builtin { group: "float", id: "method.f64.min", names: &["f64.min"], sig: "fn min(self, other: f64) -> f64", doc: "The smaller; a NaN gives the other value. Of `0.0` and `-0.0`, `-0.0` (on every target)." },
    Builtin { group: "float", id: "method.f64.max", names: &["f64.max"], sig: "fn max(self, other: f64) -> f64", doc: "The larger; a NaN gives the other value. Of `0.0` and `-0.0`, `0.0` (on every target)." },
    Builtin { group: "float", id: "method.f64.clamp", names: &["f64.clamp"], sig: "fn clamp(self, min: f64, max: f64) -> f64", doc: "`min` if below it, `max` if above it, else itself (NaN stays NaN). Panics unless `min <= max`." },
    Builtin { group: "float", id: "method.f64.powi", names: &["f64.powi"], sig: "fn powi(self, n: i32) -> f64", doc: "`self` to the integer power `n`, by repeated squaring (compiler-rt's `__powidf2`, so the same bits on every target; not always correctly rounded)." },
    Builtin { group: "float", id: "method.f64.powf", names: &["f64.powf"], sig: "fn powf(self, n: f64) -> f64", doc: "`self` to the power `n` (the C library's `pow`)." },
    Builtin { group: "float", id: "method.f64.exp", names: &["f64.exp"], sig: "fn exp(self) -> f64", doc: "e to the power `self` (the C library's `exp`)." },
    Builtin { group: "float", id: "method.f64.ln", names: &["f64.ln"], sig: "fn ln(self) -> f64", doc: "The natural logarithm (C's `log`): NaN below zero, `-inf` at zero." },
    Builtin { group: "float", id: "method.f64.log10", names: &["f64.log10"], sig: "fn log10(self) -> f64", doc: "The base-10 logarithm." },
    Builtin { group: "float", id: "method.f64.log2", names: &["f64.log2"], sig: "fn log2(self) -> f64", doc: "The base-2 logarithm." },
    Builtin { group: "float", id: "method.f64.sin", names: &["f64.sin"], sig: "fn sin(self) -> f64", doc: "The sine, of radians (`x.to_radians()` makes them from degrees)." },
    Builtin { group: "float", id: "method.f64.cos", names: &["f64.cos"], sig: "fn cos(self) -> f64", doc: "The cosine, of radians." },
    Builtin { group: "float", id: "method.f64.tan", names: &["f64.tan"], sig: "fn tan(self) -> f64", doc: "The tangent, of radians." },
    Builtin { group: "float", id: "method.f64.asin", names: &["f64.asin"], sig: "fn asin(self) -> f64", doc: "The arcsine, in radians: NaN outside -1..=1." },
    Builtin { group: "float", id: "method.f64.acos", names: &["f64.acos"], sig: "fn acos(self) -> f64", doc: "The arccosine, in radians: NaN outside -1..=1." },
    Builtin { group: "float", id: "method.f64.atan", names: &["f64.atan"], sig: "fn atan(self) -> f64", doc: "The arctangent, in radians." },
    Builtin { group: "float", id: "method.f64.atan2", names: &["f64.atan2"], sig: "fn atan2(self, other: f64) -> f64", doc: "The angle of the point (`other`, `self`): `y.atan2(x)` in radians, -π to π, as C's `atan2(y, x)`." },
    Builtin { group: "float", id: "method.f64.hypot", names: &["f64.hypot"], sig: "fn hypot(self, other: f64) -> f64", doc: "The length of the hypotenuse, sqrt(x² + y²), without overflow on the way (C's `hypot`)." },
    Builtin { group: "float", id: "method.f64.is_nan", names: &["f64.is_nan"], sig: "fn is_nan(self) -> bool", doc: "Is it NaN? (`x != x` says the same: NaN equals nothing.)" },
    Builtin { group: "float", id: "method.f64.is_finite", names: &["f64.is_finite"], sig: "fn is_finite(self) -> bool", doc: "Is it neither infinite nor NaN?" },
    Builtin { group: "float", id: "method.f64.is_infinite", names: &["f64.is_infinite"], sig: "fn is_infinite(self) -> bool", doc: "Is it `inf` or `-inf`?" },
    Builtin { group: "float", id: "method.f64.is_sign_negative", names: &["f64.is_sign_negative"], sig: "fn is_sign_negative(self) -> bool", doc: "Is its sign bit set (`-0.0`, `-inf`, a NaN with the sign)?" },
    Builtin { group: "float", id: "method.f64.is_sign_positive", names: &["f64.is_sign_positive"], sig: "fn is_sign_positive(self) -> bool", doc: "Is its sign bit clear?" },
    Builtin { group: "float", id: "method.f64.signum", names: &["f64.signum"], sig: "fn signum(self) -> f64", doc: "`1.0` or `-1.0` with its sign (`-1.0` for `-0.0`), NaN for a NaN." },
    Builtin { group: "float", id: "method.f64.copysign", names: &["f64.copysign"], sig: "fn copysign(self, sign: f64) -> f64", doc: "Its magnitude with `sign`'s sign." },
    Builtin { group: "float", id: "method.f64.to_degrees", names: &["f64.to_degrees"], sig: "fn to_degrees(self) -> f64", doc: "Radians to degrees." },
    Builtin { group: "float", id: "method.f64.to_radians", names: &["f64.to_radians"], sig: "fn to_radians(self) -> f64", doc: "Degrees to radians." },
    Builtin { group: "float", id: "method.f64.to_bits", names: &["f64.to_bits"], sig: "fn to_bits(self) -> u64", doc: "Its IEEE 754 bits. A NaN that arithmetic made may have different bits on the PC and on KlaussCPU (as in Rust)." },
    Builtin {
        group: "float",
        id: "fn.f64.from_bits",
        names: &["f64.from_bits"],
        sig: "f64.from_bits(bits: u64) -> f64",
        doc: "The f64 with these IEEE 754 bits (`f64.from_bits(0x3FF0000000000000)` is `1.0`).",
    },
    Builtin { group: "float", id: "const.f64.INFINITY", names: &["f64.INFINITY"], sig: "f64.INFINITY: f64 = inf", doc: "Infinity (∞), Rust's `f64::INFINITY`: above every finite f64. `1.0 / 0.0` is one." },
    Builtin { group: "float", id: "const.f64.NEG_INFINITY", names: &["f64.NEG_INFINITY"], sig: "f64.NEG_INFINITY: f64 = -inf", doc: "Negative infinity (−∞), Rust's `f64::NEG_INFINITY`." },
    Builtin { group: "float", id: "const.f64.NAN", names: &["f64.NAN"], sig: "f64.NAN: f64 = NaN", doc: "Not a Number, Rust's `f64::NAN` (a quiet NaN). It equals nothing, not even itself: test for one with `x.is_nan()`." },
    Builtin { group: "float", id: "const.f64.MAX", names: &["f64.MAX"], sig: "f64.MAX: f64 = 1.7976931348623157e308", doc: "The largest finite f64, (2 − 2⁻⁵²) × 2¹⁰²³, Rust's `f64::MAX`." },
    Builtin { group: "float", id: "const.f64.MIN", names: &["f64.MIN"], sig: "f64.MIN: f64 = -1.7976931348623157e308", doc: "The smallest (most negative) finite f64, `-f64.MAX`, Rust's `f64::MIN`." },
    Builtin { group: "float", id: "const.f64.MIN_POSITIVE", names: &["f64.MIN_POSITIVE"], sig: "f64.MIN_POSITIVE: f64 = 2.2250738585072014e-308", doc: "The smallest positive normal f64, 2⁻¹⁰²², Rust's `f64::MIN_POSITIVE` (the subnormals below it go down to `5e-324`)." },
    Builtin { group: "float", id: "const.f64.EPSILON", names: &["f64.EPSILON"], sig: "f64.EPSILON: f64 = 2.220446049250313e-16", doc: "The gap between 1.0 and the next f64 above it, 2⁻⁵², Rust's `f64::EPSILON` (machine epsilon)." },
    Builtin { group: "float", id: "const.f64.E", names: &["f64.E"], sig: "f64.E: f64 = 2.718281828459045", doc: "Euler's number, e, Rust's `std::f64::consts::E`." },
    Builtin { group: "float", id: "const.f64.FRAC_1_PI", names: &["f64.FRAC_1_PI"], sig: "f64.FRAC_1_PI: f64 = 0.3183098861837907", doc: "1/π, Rust's `std::f64::consts::FRAC_1_PI`." },
    Builtin { group: "float", id: "const.f64.FRAC_1_SQRT_2", names: &["f64.FRAC_1_SQRT_2"], sig: "f64.FRAC_1_SQRT_2: f64 = 0.7071067811865476", doc: "1/√2, Rust's `std::f64::consts::FRAC_1_SQRT_2`." },
    Builtin { group: "float", id: "const.f64.FRAC_2_PI", names: &["f64.FRAC_2_PI"], sig: "f64.FRAC_2_PI: f64 = 0.6366197723675814", doc: "2/π, Rust's `std::f64::consts::FRAC_2_PI`." },
    Builtin { group: "float", id: "const.f64.FRAC_2_SQRT_PI", names: &["f64.FRAC_2_SQRT_PI"], sig: "f64.FRAC_2_SQRT_PI: f64 = 1.1283791670955126", doc: "2/√π, Rust's `std::f64::consts::FRAC_2_SQRT_PI`." },
    Builtin { group: "float", id: "const.f64.FRAC_PI_2", names: &["f64.FRAC_PI_2"], sig: "f64.FRAC_PI_2: f64 = 1.5707963267948966", doc: "π/2, Rust's `std::f64::consts::FRAC_PI_2`." },
    Builtin { group: "float", id: "const.f64.FRAC_PI_3", names: &["f64.FRAC_PI_3"], sig: "f64.FRAC_PI_3: f64 = 1.0471975511965979", doc: "π/3, Rust's `std::f64::consts::FRAC_PI_3`." },
    Builtin { group: "float", id: "const.f64.FRAC_PI_4", names: &["f64.FRAC_PI_4"], sig: "f64.FRAC_PI_4: f64 = 0.7853981633974483", doc: "π/4, Rust's `std::f64::consts::FRAC_PI_4`." },
    Builtin { group: "float", id: "const.f64.FRAC_PI_6", names: &["f64.FRAC_PI_6"], sig: "f64.FRAC_PI_6: f64 = 0.5235987755982989", doc: "π/6, Rust's `std::f64::consts::FRAC_PI_6`." },
    Builtin { group: "float", id: "const.f64.FRAC_PI_8", names: &["f64.FRAC_PI_8"], sig: "f64.FRAC_PI_8: f64 = 0.39269908169872414", doc: "π/8, Rust's `std::f64::consts::FRAC_PI_8`." },
    Builtin { group: "float", id: "const.f64.LN_10", names: &["f64.LN_10"], sig: "f64.LN_10: f64 = 2.302585092994046", doc: "ln 10, Rust's `std::f64::consts::LN_10`." },
    Builtin { group: "float", id: "const.f64.LN_2", names: &["f64.LN_2"], sig: "f64.LN_2: f64 = 0.6931471805599453", doc: "ln 2, Rust's `std::f64::consts::LN_2`." },
    Builtin { group: "float", id: "const.f64.LOG10_2", names: &["f64.LOG10_2"], sig: "f64.LOG10_2: f64 = 0.3010299956639812", doc: "log₁₀ 2, Rust's `std::f64::consts::LOG10_2`." },
    Builtin { group: "float", id: "const.f64.LOG10_E", names: &["f64.LOG10_E"], sig: "f64.LOG10_E: f64 = 0.4342944819032518", doc: "log₁₀ e, Rust's `std::f64::consts::LOG10_E`." },
    Builtin { group: "float", id: "const.f64.LOG2_10", names: &["f64.LOG2_10"], sig: "f64.LOG2_10: f64 = 3.321928094887362", doc: "log₂ 10, Rust's `std::f64::consts::LOG2_10`." },
    Builtin { group: "float", id: "const.f64.LOG2_E", names: &["f64.LOG2_E"], sig: "f64.LOG2_E: f64 = 1.4426950408889634", doc: "log₂ e, Rust's `std::f64::consts::LOG2_E`." },
    Builtin { group: "float", id: "const.f64.PI", names: &["f64.PI"], sig: "f64.PI: f64 = 3.141592653589793", doc: "Archimedes' constant, π, Rust's `std::f64::consts::PI`.

```kl
fn main() {
    let r = 2.0;
    print(f64.PI * r * r, \" \", f64.TAU == 2.0 * f64.PI, \" \", f64.FRAC_PI_2.sin(), \"\\n\");
}
```" },
    Builtin { group: "float", id: "const.f64.SQRT_2", names: &["f64.SQRT_2"], sig: "f64.SQRT_2: f64 = 1.4142135623730951", doc: "√2, Rust's `std::f64::consts::SQRT_2`." },
    Builtin { group: "float", id: "const.f64.TAU", names: &["f64.TAU"], sig: "f64.TAU: f64 = 6.283185307179586", doc: "The full circle constant, τ = 2π, Rust's `std::f64::consts::TAU`." },
    Builtin { group: "float", id: "const.f64.MANTISSA_DIGITS", names: &["f64.MANTISSA_DIGITS"], sig: "f64.MANTISSA_DIGITS: u32 = 53", doc: "The number of significant binary digits of an f64, the implicit leading bit included, Rust's `f64::MANTISSA_DIGITS`. A `u32`, as in Rust, like the other integer constants of f64.

```kl
fn main() {
    let bits: u32 = f64.MANTISSA_DIGITS;
    print(bits, \" \", f64.DIGITS, \" \", f64.MAX_EXP, \" \", f64.MIN_10_EXP, \"\\n\");
}
```" },
    Builtin { group: "float", id: "const.f64.DIGITS", names: &["f64.DIGITS"], sig: "f64.DIGITS: u32 = 15", doc: "The number of decimal digits an f64 surely holds: a decimal of 15 significant digits reads back unchanged after going through an f64. Rust's `f64::DIGITS`." },
    Builtin { group: "float", id: "const.f64.RADIX", names: &["f64.RADIX"], sig: "f64.RADIX: u32 = 2", doc: "The radix (base) of an f64's exponent, Rust's `f64::RADIX`." },
    Builtin { group: "float", id: "const.f64.MAX_EXP", names: &["f64.MAX_EXP"], sig: "f64.MAX_EXP: i32 = 1024", doc: "One more than the largest power of two an f64's exponent reaches: every finite f64 is below 2^1024. Rust's `f64::MAX_EXP`." },
    Builtin { group: "float", id: "const.f64.MIN_EXP", names: &["f64.MIN_EXP"], sig: "f64.MIN_EXP: i32 = -1021", doc: "One more than the smallest power of two a normal f64's exponent reaches: every normal f64 is at least 0.5 × 2^-1021 in size. Rust's `f64::MIN_EXP`." },
    Builtin { group: "float", id: "const.f64.MAX_10_EXP", names: &["f64.MAX_10_EXP"], sig: "f64.MAX_10_EXP: i32 = 308", doc: "The largest n such that 10^n is a finite f64, Rust's `f64::MAX_10_EXP`." },
    Builtin { group: "float", id: "const.f64.MIN_10_EXP", names: &["f64.MIN_10_EXP"], sig: "f64.MIN_10_EXP: i32 = -307", doc: "The smallest n such that 10^n is a normal f64, Rust's `f64::MIN_10_EXP`." },
    Builtin {
        group: "types",
        id: "const.int",
        names: &["int.MIN", "int.MAX"],
        sig: "i8.MIN i8.MAX ... u64.MIN u64.MAX",
        doc: "An integer type's smallest and largest value, of that type (`u8.MAX` is 255, `i64.MIN` -9223372036854775808).",
    },
    Builtin { group: "types", id: "type.unit", names: &["()"], sig: "()", doc: "The unit type, of a function without `-> T`: its one value is `()` (`Result<(), E>`, `Ok(())`)." },
    Builtin { group: "types", id: "type.never", names: &["!"], sig: "!", doc: "A function's result type when it never returns (`os.exit`, `panic`): a call of one fits any type." },
    Builtin {
        group: "types",
        id: "type.str",
        names: &["str"],
        sig: "str",
        doc: "A read-only view of bytes: a pointer and a length (`.len`). String literals are strs. By convention the bytes are UTF-8, but the language doesn't check. Not NUL-terminated: `c.string` makes a C string.",
    },
    Builtin {
        group: "types",
        id: "type.String",
        names: &["String"],
        sig: "String",
        doc: "A growable string builder on the heap: a `[dyn]u8` whose `append` adds the text of any values. An owner: it moves, and is dropped (freed) at the end of its scope, or earlier by `free` or `drop`.",
    },
    Builtin { group: "types", id: "type.array", names: &["[N]T"], sig: "[N]T", doc: "A fixed-size array, a value: `[1, 2, 3]` or `[0; N]`. N is a constant expression." },
    Builtin {
        group: "types",
        id: "type.slice",
        names: &["[]T", "[]const T"],
        sig: "[]T   []const T",
        doc: "A slice: a view of elements, a pointer and a length. `[]const T` only reads; a `[]T` converts to it. Views live only in parameters, locals and temporaries.",
    },
    Builtin {
        group: "types",
        id: "type.dyn",
        names: &["[dyn]T", "dyn"],
        sig: "[dyn]T",
        doc: "A growable array on the heap: `[]` is the empty one, `append` adds elements. An owner: it moves, and is dropped at the end of its scope (each element dropped, then the memory freed), or earlier by `drop` (`free` frees the memory only).",
    },
    Builtin {
        group: "types",
        id: "type.ptr",
        names: &["*T", "*const T"],
        sig: "*T   *const T",
        doc: "A pointer, a view: `&x` makes one, `*p` follows it, `p.field` reaches through it. `*const T` only reads; a `*T` converts to it. May be `null`.",
    },
    Builtin {
        group: "types",
        id: "type.box",
        names: &["box T", "box []T", "box"],
        sig: "box T   box []T",
        doc: "The owner of a value, or of a slice, on the heap (`alloc`). It moves, and is dropped at the end of its scope (the value dropped, then the memory freed), or earlier by `drop` (`free` frees the memory only). It lends a `*T` or `[]T` where a view is expected.",
    },
    Builtin {
        group: "types",
        id: "type.raw",
        names: &["*raw T", "[]raw T", "raw"],
        sig: "*raw T   []raw T",
        doc: "A raw pointer or slice: not tracked by the ownership checks, may be stored anywhere, followed only in `unsafe` code. For C's memory (the guide's chapter 16).",
    },
    Builtin { group: "types", id: "type.fn", names: &["fn(A) -> R"], sig: "fn(A, B) -> R", doc: "A function value: a function's name, or `T.method`; may be `null`." },
    Builtin {
        group: "types",
        id: "type.tuple",
        names: &["(A, B)", "tuple"],
        sig: "(A, B)   (A,)",
        doc: "A tuple: values of any types side by side, `(1, \"a\")`, its elements `t.0`, `t.1`; `(x,)` has one. `let (a, b) = t;` and patterns take one apart. `==` compares, `print` writes `(1, \"a\")`. A tuple holding an owner is an owner (it moves), one holding a view a view (it lives only in parameters, locals and temporaries); one can't hold both. Not across C.

```kl
let t = (3, \"three\");
let (n, s) = t;
assert_eq(t.0, n);
assert_eq(s, \"three\");
```",
    },
    Builtin {
        group: "types",
        id: "fn.from_int",
        names: &["from_int", "E.from_int"],
        sig: "fn E.from_int(n) -> Option<E>",
        doc: "The variant of the C-like enum E whose value is the integer n (of any integer type), or `None`: every C-like enum has it. `n as E` is the same, but panics when n is no variant's value.

```kl
enum Color: u8 { Red, Green, Blue }

fn main() {
    assert_eq(Color.from_int(2), Some(Color.Blue));
    assert(Color.from_int(7).is_none());
    assert_eq(1 as Color, Color.Green);
}
```",
    },
    // ---- layout (milestone H) --------------------------------------------
    Builtin {
        group: "layout",
        id: "fn.size_of",
        names: &["size_of"],
        sig: "fn size_of(T) -> integer",
        doc: "The size of a `T` in bytes, padding included (the distance between two elements of a `[N]T`). The argument is a type, as `alloc`'s is; the result is an integer constant of the type the context wants, as a literal is (else i64).

```kl
#[repr(packed)]
struct Header { kind: u8, len: u32 }

fn main() {
    let buf: [size_of(Header)]u8 = [0; size_of(Header)];
    print(size_of(Header), \" \", size_of((u8, u32)), \" \", buf.len, \"\\n\");
}
```",
    },
    Builtin {
        group: "layout",
        id: "fn.align_of",
        names: &["align_of"],
        sig: "fn align_of(T) -> integer",
        doc: "The alignment of a `T` in bytes: a `T`'s address is a multiple of it. 1 for a packed struct; at least N for an `#[repr(align(N))]` one.",
    },
    Builtin {
        group: "layout",
        id: "fn.offset_of",
        names: &["offset_of"],
        sig: "fn offset_of(T, field) -> integer",
        doc: "The offset in bytes of a struct's field (or a tuple's element, `offset_of((u8, u32), 1)`) from the start of the struct.",
    },
    // ---- atomics (milestone H) -------------------------------------------
    Builtin {
        group: "atomics",
        id: "fn.atomics",
        names: &["load", "store", "swap", "compare_exchange", "fetch_add", "fetch_sub", "fetch_and", "fetch_or", "fetch_xor", "fetch_max", "fetch_min", "fetch_nand"],
        sig: "x.load() -> T\nx.store(v: T)\nx.swap(v: T) -> T\nx.compare_exchange(current: T, new: T) -> Result<T, T>\nx.fetch_add(v: T) -> T   (also fetch_sub, fetch_and, fetch_or, fetch_xor, fetch_max, fetch_min, fetch_nand)\neach with an ordering last: x.load(order: Ordering), x.fetch_add(v: T, order: Ordering), x.compare_exchange(current: T, new: T, success: Ordering, failure: Ordering)",
        doc: "Atomic operations on the integer or bool `x`: a `shared var` (or an element of a shared array), or what a pointer `x` points to (`*T`; a `*raw T` in `unsafe`; only `load` through a `*const T`). Each `fetch_` operation stores the result of the operation on the old value and `v`, and gives the old value (`fetch_nand`: `!(old & v)`); `swap` stores `v` and gives the old value; `compare_exchange` stores `new` only if the value is `current`, giving `Ok(previous)` if it did and `Err(actual)` if it didn't. A bool has Rust's `AtomicBool`'s: `load`, `store`, `swap`, `compare_exchange`, `fetch_and`, `fetch_or`, `fetch_xor`, `fetch_nand`.

Without an ordering each is sequentially consistent (`SeqCst`). With `use atomic.{Ordering};` an ordering may be given last, a constant: `x.load(Ordering.Acquire)`, `x.store(v, Ordering.Release)`, `x.fetch_add(1, Ordering.Relaxed)`, and a `compare_exchange`'s two, on success and on failure. As in Rust, a load can't be `Release` or `AcqRel`, a store can't be `Acquire` or `AcqRel`, and a failure ordering can't be `Release` or `AcqRel`.

```kl
shared var hits: u32 = 0;

fn main() {
    hits.fetch_add(1);
    let was = hits.swap(10);
    match hits.compare_exchange(10, 11) {
        Ok(old) => print(\"was \", was, \", then \", old, \"\\n\"),
        Err(now) => print(\"someone else: \", now, \"\\n\"),
    }
}
```",
    },
    Builtin { group: "atomics", id: "method.atomic.fetch_update", names: &["fetch_update"], sig: "x.fetch_update(f: FnMut(T) -> Option<T>) -> Result<T, T>", doc: "Reads the value, calls `f` with it and writes what `f` gives with a `compare_exchange`, again with the new value until no one changed it meanwhile (milestone J-b): `Ok(old)` when it wrote, `Err(current)` when `f` gave `None`. Rust's, sequentially consistent (no orderings). `f` may run more than once." },
    // ---- bounds (milestone U) --------------------------------------------
    Builtin { group: "bounds", id: "bound.Copy", names: &["Copy"], sig: "T: Copy", doc: "A `T: Copy` is plain data: using it copies it (assignment, passing and returning, `xs[i]` and `*p` read by value, `for x in xs` by value, `[x; n]`). Without it a `T` moves, as a String does, and can't be moved out of an element or a view. A type is `Copy` when it owns no memory and has no `Drop`: Kl's `Copy` is structural, not declared. Implies `Clone`.\n\nExamples: `i64`, `f64`, `bool`, `[4]u8`, `(i64, bool)`, `*raw u8` have it; `String`, `[dyn]i64`, `box i64`, `Option<String>` don't." },
    Builtin { group: "bounds", id: "bound.Clone", names: &["Clone"], sig: "T: Clone", doc: "`clone(x)` of a `T`: a deep copy, each owner in it copied too. Every type has it but a view (assignment copies one), a type holding an `os.File` (a copy would have the same file descriptor, closed twice), and a type with a `Drop` but no `impl Clone` of its own, or holding one (a copy of its bytes would run its `drop` twice).\n\nExamples: `i64`, `String`, `[dyn]i64`, `box i64`, `Option<String>` have it; `os.File` doesn't." },
    Builtin { group: "bounds", id: "bound.PartialEq", names: &["PartialEq"], sig: "T: PartialEq", doc: "`==` and `!=` on two `T`s, by content (strings, arrays, slices and `[dyn]` arrays element by element, structs field by field, enums by variant and values; pointers and boxes by address). Every type has it but those holding a union (nothing to compare) and those comparing a raw slice by value (which needs `unsafe`).\n\nExamples: `i64`, `f64`, `String`, `[2]f64`, `(i64, String)`, `box i64` have it; `[]raw u8` doesn't." },
    Builtin { group: "bounds", id: "bound.Eq", names: &["Eq"], sig: "T: Eq", doc: "`PartialEq`, and `==` is an equivalence: no f64 compared by value (NaN isn't equal to itself). Adds no operation; sorting and searching ask for it. Implies `PartialEq`.\n\nExamples: `i64`, `String`, `[2]u8`, `bool` have it; `f64`, `[2]f64`, `(i64, f64)` don't." },
    Builtin { group: "bounds", id: "bound.PartialOrd", names: &["PartialOrd"], sig: "T: PartialOrd", doc: "`<`, `<=`, `>` and `>=` on two `T`s: integers, f64, bool (`false < true`, milestone W), strings, arrays, slices and `[dyn]` arrays of an integer type (in lexicographic order), and structs and enums that derive it (`#[derive(PartialOrd)]`) or implement it. Implies `PartialEq`.\n\nExamples: `i64`, `u8`, `f64`, `bool`, `String`, `[4]u8`, `[dyn]i64` have it; `(i64, i64)`, `Option<i64>`, `[2]f64` don't." },
    Builtin { group: "bounds", id: "bound.Ord", names: &["Ord"], sig: "T: Ord", doc: "`PartialOrd`, and the order is total: no f64 (NaN isn't ordered against anything). Adds no operation; sorting asks for it. Implies `Eq` and `PartialOrd`.\n\nExamples: `i64`, `u8`, `bool`, `String`, `[4]u8` have it; `f64`, `[2]f64` don't." },
    Builtin { group: "bounds", id: "bound.Debug", names: &["Debug"], sig: "T: Debug", doc: "A `T` printed inside another value: `print(Some(x))`, a struct holding a `T`, `assert_eq`'s values, the `Err(e)` that `unwrap` prints. Every type has it (Kl prints any value).\n\nExamples: `i64`, `String`, `Option<String>`, `[dyn]i64` have it." },
    Builtin { group: "bounds", id: "bound.Display", names: &["Display"], sig: "T: Display", doc: "A `T` printed at the top: `print(x)`, `os.eprint(x)`, `format(x)`, `append(&s, x)` to a String. Every type has it (Kl prints any value; Rust's `Option` and structs have no `Display`).\n\nExamples: `i64`, `String`, `Option<i64>` have it." },
    Builtin { group: "bounds", id: "bound.From", names: &["From"], sig: "impl From<S> for T { fn from(value: S) -> T { ... } }", doc: "A conversion that can't fail (milestone I): `T.from(x)`, and `x.into()` where a `T` is expected. Every type converts from itself; klc's number types convert from the narrower ones, Rust's lossless list (each is `x as T`):\n\n| From | Into (`T.from(x)`, `x.into()`) |\n|---|---|\n| `u8` | `u16`, `u32`, `u64`, `i16`, `i32`, `i64`, `f64` |\n| `u16` | `u32`, `u64`, `i32`, `i64`, `f64` |\n| `u32` | `u64`, `i64`, `f64` |\n| `u64` | |\n| `i8` | `i16`, `i32`, `i64`, `f64` |\n| `i16` | `i32`, `i64`, `f64` |\n| `i32` | `i64`, `f64` |\n| `i64` | |\n| `f64` | |\n| `bool` | `u8`, `u16`, `u32`, `u64`, `i8`, `i16`, `i32`, `i64`, `f64` |\n\n`TryFrom` is there between every two integer types. A program's type gives itself conversions with `impl From<S> for T`, and `?` converts an error with it.\n\nExamples: `i64.from(b)` for a `u8` `b`; `let x: f64 = n.into();` for an `i32` `n`." },
    Builtin { group: "bounds", id: "bound.Into", names: &["Into"], sig: "S: Into<T>", doc: "`x.into()`: `T.from(x)`, the target from the type expected. klc gives every type `Into<T>` exactly when `T: From` of it, so a program implements `From`, never `Into` (an `impl Into` is refused, with the fix that turns it round). A bound `S: Into<i64>` accepts every type `i64` converts from." },
    Builtin { group: "bounds", id: "bound.TryFrom", names: &["TryFrom"], sig: "impl TryFrom<S> for T { type Error = E; fn try_from(value: S) -> Result<T, E> { ... } }", doc: "A conversion that may fail (milestone I): `T.try_from(x)` is `Ok` when `x` fits, an `Err` when it doesn't. klc implements it between every two integer types (the same type included), with `num.TryFromIntError` as the error: `u8.try_from(300)` is an `Err`, `u8.try_from(200)` is `Ok(200)`." },
    Builtin { group: "bounds", id: "bound.TryInto", names: &["TryInto"], sig: "S: TryInto<T>", doc: "`x.try_into()`: `T.try_from(x)`, as `Into` is `From`'s; its `Error` is `T`'s. `let b: u8 = n.try_into()?;` converts and returns the error." },
    Builtin { group: "bounds", id: "bound.Iterator", names: &["Iterator"], sig: "impl Iterator for T { type Item = X; fn next(var self) -> Option<X> { ... } }", doc: "A source of values, one at a time (milestone I): `next` gives `Some(x)` until it gives `None`, and `for x in it` calls it (moving `it` in; `for x in &it` advances it in place, and a `box` of one is looped over too). Its provided methods run it: `count`, `last`, `nth`, `sum`, `product`, `max`, `min`; or wrap it in one of lib/iter.kl's adapters: `enumerate`, `zip`, `chain`, `take`, `skip`, `step_by`, `peekable`. Milestone E's gather its values: `collect` (into the type expected, `FromIterator`), `partition`, and the built-in `unzip`. klc gives the ranges theirs (`(0..10).sum()`, `(1..=5).zip(fib())`), and `into_iter()` makes one of a `[dyn]T` or `box []T` that gives its elements by value. A type with an `impl Iterator` moves (it is never `Copy`: a copy would run on its own). Milestone J-b's take a function: the adapters `map`, `filter`, `filter_map`, `take_while`, `skip_while`, `map_while`, `inspect`, `flat_map`, `scan` (which keep it: one holding views makes the adapter a view, milestone V-a) and the consumers `for_each`, `fold`, `reduce`, `any`, `all`, `find`, `find_map`, `position`, `max_by_key`, `min_by_key`, `max_by`, `min_by` (which only call it).\n\nExamples: `let t: u64 = fib(100).sum();`, `for (i, x) in it.enumerate().skip(2) { ... }`." },
    Builtin { group: "bounds", id: "bound.FromIterator", names: &["FromIterator"], sig: "impl FromIterator<A> for T { fn from_iter<I: Iterator<Item = A>>(it: I) -> T { ... } }", doc: "What can be built from an iterator's values (milestone E): `collect` calls it, building the type expected of it (`let v: [dyn]i64 = it.collect();`, `it.collect.<String>()`); never guessed. klc's library has it for `[dyn]T` (of `T`s) and `String` (of `String`s); `Option<C>` and `Result<C, E>` have it by rule wherever `C` has it: the values up to the first `None` (then `None`) or `Err` (then that `Err`), nothing after it pulled (Rust's). A collection of yours implements it to be collected into. Not `box []T`, `()` or tuples.\n\nExample: `let o: Option<[dyn]i64> = words.into_iter().map(parse).collect();`." },
    Builtin { group: "bounds", id: "bound.DoubleEndedIterator", names: &["DoubleEndedIterator"], sig: "impl DoubleEndedIterator for T { fn next_back(var self) -> Option<X> { ... } }", doc: "An iterator that can also give its values from the back (milestone E): `next_back` gives the last value not yet given, and the provided `rev`, `nth_back`, `rfind` and `rfold` use it. klc gives it to the ranges, `into_iter()` of a `[dyn]T` or `box []T`, and the adapters `map`, `filter`, `filter_map`, `inspect`, `chain`, `peekable` and `rev`; `enumerate`, `zip`, `take`, `skip` and `step_by` would need their length (Rust's `ExactSizeIterator`, which Kl doesn't have yet).\n\nExample: `let last_three: [dyn]i64 = v.into_iter().rev().take(3).collect();`." },
    Builtin { group: "bounds", id: "bound.FnOnce", names: &["FnOnce"], sig: "F: FnOnce(A, B) -> R", doc: "What can be called once (milestone J): every closure and every function value (`fn(A) -> R`, unless its result is a view or `!`). `f(a, b)` calls it, moving `f`. The argument types are written only in parentheses, `FnOnce(i64, str) -> String` (`-> R` left out: `()`); `F.Output` is the result. A closure that gives away something it owns (`move || s`) has only this one. No type of a program can implement it.\n\nExample: `fn once<F: FnOnce() -> String>(f: F) -> String { f() }`." },
    Builtin { group: "bounds", id: "bound.FnMut", names: &["FnMut"], sig: "F: FnMut(A, B) -> R", doc: "What can be called more than once, changing itself (milestone J): a closure that writes what it captures (`|x| total += x`), and every `Fn`. Calling one needs a `var` (`var f = f;` for a parameter), unless it holds views (a view closure is called by copy). Also a `*G` of a `G: FnMut`.\n\nExample: `fn twice<F: FnMut()>(f: F) { var f = f; f(); f(); }`." },
    Builtin { group: "bounds", id: "bound.Fn", names: &["Fn"], sig: "F: Fn(A, B) -> R", doc: "What can be called through a read-only view (milestone J): a closure that changes nothing it captures, and every function value. Also a `*const G` of a `G: Fn`. A closure is `Copy` when what it captures is, and never compared or printed.\n\nExample: `fn apply<F: Fn(i64) -> i64>(f: F, x: i64) -> i64 { f(x) }`; `apply(|x| x * 2, 4)`." },
    Builtin { group: "bounds", id: "bound.Drop", names: &["Drop"], sig: "impl Drop for T { fn drop(var self) { ... } }", doc: "Cleanup that runs when a value is dropped, before what it owns is freed: for what Kl's ownership doesn't see (memory behind a raw pointer, C's memory, a count kept elsewhere). It runs at every drop: at the end of the value's scope (or a `return`, `break` or `continue` leaving it), when an assignment replaces the value, and at `drop(x)`. Never on a value whose bytes are all zero (what `take` and `alloc` leave), never at `free` (shallow) or `forget`. A type with a `Drop` is move-only (never `Copy`). Not a bound: every type can be given to `drop`." },
    Builtin { group: "bounds", id: "fn.drop", names: &["drop"], sig: "drop(x: T)", doc: "Moves `x` in and frees everything it owns, deep, now rather than where its scope ends (where an owner is dropped by itself): each part's `Drop` first (unless its bytes are all zero), then its fields, elements and payloads in order, a String's, `[dyn]` array's or box's memory freed; nothing through a view or a raw pointer. For every type; of one that owns nothing and has no `Drop`, a warning (it does nothing). A program's own `drop` (a function, an import, a local) hides it." },
    Builtin { group: "bounds", id: "fn.forget", names: &["forget"], sig: "forget(x: T)", doc: "Moves `x` in and does nothing with it (Rust's `mem::forget`): it is never dropped, so its `Drop` doesn't run and what it owns isn't freed. For memory something else still uses (a raw pointer kept by C or by a structure of raw pointers). Of a view or a raw pointer, an error; of a type that owns nothing and has no `Drop`, a warning (it does nothing). A program's own `forget` hides it." },
    Builtin { group: "bounds", id: "type.Formatter", names: &["Formatter"], sig: "f: *Formatter", doc: "Where `Debug`'s and `Display`'s `fmt` write: standard output or error, a String being built, a panic's message. Opaque, never a value: only behind a `*Formatter`, `fmt`'s parameter. A program's own `Formatter` hides it." },
    Builtin { group: "bounds", id: "fn.Formatter.write", names: &["Formatter.write"], sig: "f.write(values...)", doc: "Writes each value to the formatter as `print` shows it at the top (`Display`: a str unquoted)." },
    Builtin { group: "bounds", id: "fn.Formatter.write_debug", names: &["Formatter.write_debug"], sig: "f.write_debug(values...)", doc: "Writes each value to the formatter as inside another value (`Debug`: a str quoted), Rust's `{:?}`." },
];

/// The built-in that a code span's text names, if any: its id.
pub fn find(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.names.contains(&name))
}

/// The first paragraph of a description.
pub fn first_paragraph(doc: &str) -> &str {
    doc.split("\n\n").next().unwrap_or(doc).trim()
}

/// What the language server shows for the built-in it calls `name`
/// (`print`, `eprint`, `len`, `Some`, `unwrap`...): its signature and
/// description. `unwrap`, `expect` and `unwrap_or` are `Option`'s and
/// `Result`'s: both are described.
pub fn lsp(name: &str) -> Option<(&'static str, String)> {
    if matches!(name, "unwrap" | "expect" | "unwrap_or") {
        let o = find(&format!("Option.{name}"))?;
        let r = find(&format!("Result.{name}"))?;
        return Some((o.sig, format!("On an `Option`: {}\n\nOn a `Result`: {}", first_paragraph(o.doc), first_paragraph(r.doc))));
    }
    find(name).map(|b| (b.sig, b.doc.to_string()))
}

/// A method of one of the prelude's traits, as lib/prelude.kl declares it
/// (milestone W's review, T12).
pub struct PreludeMethod {
    pub name: String,
    /// Its signature as written, without the body or `;`.
    pub sig: String,
    /// Has the trait a body for it (an `impl` needn't write it)?
    pub provided: bool,
    /// Its doc comment (Markdown).
    pub doc: String,
}

/// The prelude's trait `name` as lib/prelude.kl declares it (milestone W's
/// review, T12): its declaration, each provided method's body left out
/// (`{ ... }`), and its methods; None if the prelude has no such trait.
pub fn prelude_trait(name: &str) -> Option<(String, Vec<PreludeMethod>)> {
    let lines: Vec<&str> = crate::driver::PRELUDE_KL.lines().collect();
    let start = lines.iter().position(|l| {
        l.strip_prefix("pub trait ").and_then(|r| r.strip_prefix(name)).is_some_and(|r| r.starts_with([' ', ':', '{', '<']))
    })?;
    let head = lines[start].trim_end();
    if head.ends_with("{}") {
        return Some((head.to_string(), Vec::new()));
    }
    let mut decl = format!("{head}\n");
    let mut methods = Vec::new();
    let mut doc: Vec<&str> = Vec::new();
    let mut k = start + 1;
    while k < lines.len() && lines[k] != "}" {
        let l = lines[k];
        if let Some(d) = l.trim_start().strip_prefix("///") {
            doc.push(d.strip_prefix(' ').unwrap_or(d));
        } else if l.starts_with("    type ") || l.starts_with("    let ") {
            // An associated type or constant (milestone I).
            decl.push_str(&format!("{}\n", l.trim_end()));
            doc.clear();
        } else if let Some(sig) = l.strip_prefix("    fn ") {
            let mut sig = format!("fn {sig}");
            // A `where` clause on lines of its own (milestone I-b:
            // `Iterator.max`), to the body's `{` or the `;`.
            while !sig.trim_end().ends_with(['{', ';']) && k + 1 < lines.len() && lines[k + 1].starts_with("    ") {
                k += 1;
                let next = lines[k].trim();
                sig = format!("{} {next}", sig.trim_end());
            }
            let sig = sig.replace(" where ", "\n    where\n        ").replace(", {", " {").replace(",\n", "\n");
            let provided = sig.trim_end().ends_with('{');
            let sig = sig.trim_end().trim_end_matches(['{', ';']).trim_end().to_string();
            let mname = sig["fn ".len()..].split(['(', '<']).next().unwrap_or("").to_string();
            decl.push_str(&format!("    {sig}{}\n", if provided { " { ... }" } else { ";" }));
            methods.push(PreludeMethod { name: mname, sig, provided, doc: doc.join("\n") });
            doc.clear();
            if provided {
                // Its body, to the `}` at the method's indentation.
                while k < lines.len() && lines[k] != "    }" {
                    k += 1;
                }
            }
        } else {
            doc.clear();
        }
        k += 1;
    }
    decl.push('}');
    Some((decl, methods))
}
