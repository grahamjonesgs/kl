//! The built-ins' reference (milestone G): what `klc doc` shows on its
//! built-ins page, what a doc comment's code span (`print`,
//! `Option.unwrap`) links to, and what the language server shows on hover,
//! in completion and in signature help (`lsp`). The descriptions follow the guide's
//! reference chapter (docs/guide/18-reference.md); each is Markdown, and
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
        "The owners (`box T`, `box []T`, `[dyn]T` and `String`) are made by `alloc`, `[]` and `append`, and given back by `free`; `take`, `swap` and `clone` move and copy them. The guide's chapter 6.",
    ),
    (
        "layout",
        "Memory layout",
        "The size, alignment and field offsets klc gives a type, the same on every target and, for a struct that crosses to C, the same as C's: compile-time integers, usable in constants and array lengths (not in a struct's or enum's own array lengths, which are worked out before the layouts). `#[repr(packed)]` and `#[repr(align(N))]` change a struct's layout. The guide's chapter 14.",
    ),
    (
        "atomics",
        "Atomic operations",
        "Read-modify-writes that no interrupt handler (or signal handler under Linux) can come between, on a `shared` integer variable (or an element of a shared array) or through a pointer to an integer: Rust's names, sequentially consistent (Kl has no weaker orderings). On KlaussCPU each is a call of `__sync_*`: musl's LR/SC loops under Linux, klausscpu-runtime's (interrupts off) on bare metal. The guide's chapter 16.",
    ),
    (
        "option",
        "Option",
        "`Option<T>` is a value that may be absent: `Some(x)` or `None`. The variants are written bare, and the type comes from where they are used. An `Option` of an owner is an owner, one of a view a view. The guide's chapter 9.",
    ),
    ("result", "Result", "`Result<T, E>` is a value or an error: `Ok(x)` or `Err(e)`. `?` returns an error to the caller unchanged (no conversion). The guide's chapter 9."),
    (
        "strings",
        "Strings, slices and growable arrays",
        "What `str`, `String`, arrays, slices and `[dyn]T` do without a library. `text` has more for strs (trimming, finding, splitting, `parse_int`), and `fmt` numbers padded to a width.",
    ),
    ("loops", "Ranges in loops", "A `for` loop runs over a range of integers, `lo..hi` (to before `hi`) or `lo..=hi` (to `hi` itself). In parentheses, the range takes adapters in any order and number. A range is a `for` loop's sequence only: Kl has no range values. The guide's chapter 3."),
    ("types", "Types", "Kl's built-in types. The guide's chapter 2 and the reference chapter's table."),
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
        doc: "A new String holding the values' text, as `print` would write them. It allocates, so it can't be used in a handler; `free` the String when done.

```kl
let s = format(\"x=\", 42, \" ok=\", true);
defer free(s);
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
defer free(s);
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
        doc: "Zeroed memory on the heap: one `T`, owned by a `box T`, or `n` elements, owned by a `box []T`. The first argument is a type. `free` gives it back.

```kl
struct Point { x: i64, y: i64 }

fn main() {
    var p = alloc(Point);
    defer free(p);
    p.x = 3;
    var xs = alloc([]u8, 4);
    defer free(xs);
    xs[0] = 7;
    print(p.x + xs[0] as i64, \"\\n\");
}
```",
    },
    Builtin {
        group: "memory",
        id: "fn.free",
        names: &["free"],
        sig: "fn free(x: box T | box []T | [dyn]T | String)",
        doc: "Frees an owner: a `box T`, a `box []T`, a `[dyn]T` array or a String (whose `free` of the empty value, `null` or `[]`, does nothing). The owner is moved into `free`, so it can't be used after. Only memory from Kl's heap: memory from C goes back with `c.free`.",
    },
    Builtin {
        group: "memory",
        id: "fn.append",
        names: &["append"],
        sig: "fn append(xs: *[dyn]T, values: T...)\nfn append(s: *String, values...)",
        doc: "Adds elements at the end of a `[dyn]T` array, growing it (the capacity starts at 4 and doubles), or the text of any values to a String. It takes a pointer, so a function can append to its caller's array.

```kl
var xs: [dyn]i64 = [];
defer free(xs);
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
    // ---- strings and arrays ------------------------------------------------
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
        sig: "for i in (lo..hi).rev() { ... }",
        doc: "The range the other way round: from its last value down to its first. `(0..5).rev()` gives 4, 3, 2, 1, 0.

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
        sig: "for i in (lo..hi).step_by(k) { ... }",
        doc: "Every k-th value of the range, starting with its first: `(0..10).step_by(3)` gives 0, 3, 6, 9. A step of 0 (or below) panics. The values never pass the range's end, even near an integer type's limits: `(250..=255).step_by(2)` on a u8 gives 250, 252, 254. After `.rev()` it steps down from the last value.

```kl
var n = 0;
for i in (0..10).step_by(3) {
    n += i;
}
assert_eq(n, 18);
```",
    },
    // ---- types -----------------------------------------------------------
    Builtin {
        group: "types",
        id: "type.int",
        names: &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"],
        sig: "i8 i16 i32 i64 u8 u16 u32 u64",
        doc: "Integers, signed and unsigned. Arithmetic wraps; `/` and `%` by zero panic. An integer literal's type comes from its context, else `i64`. `as` converts between them (and from `bool` and C-like enums).",
    },
    Builtin { group: "types", id: "type.bool", names: &["bool"], sig: "bool", doc: "`true` or `false`." },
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
        doc: "A growable string builder on the heap: a `[dyn]u8` whose `append` adds the text of any values. An owner: it moves, and is `free`d.",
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
        doc: "A growable array on the heap: `[]` is the empty one, `append` adds elements, `free` frees them. An owner: it moves.",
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
        doc: "The owner of a value, or of a slice, on the heap (`alloc`). It moves; `free` frees it. It lends a `*T` or `[]T` where a view is expected.",
    },
    Builtin {
        group: "types",
        id: "type.raw",
        names: &["*raw T", "[]raw T", "raw"],
        sig: "*raw T   []raw T",
        doc: "A raw pointer or slice: not tracked by the ownership checks, may be stored anywhere, followed only in `unsafe` code. For C's memory (the guide's chapter 13).",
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
        names: &["load", "store", "swap", "compare_exchange", "fetch_add", "fetch_sub", "fetch_and", "fetch_or", "fetch_xor", "fetch_max", "fetch_min"],
        sig: "x.load() -> T\nx.store(v: T)\nx.swap(v: T) -> T\nx.compare_exchange(current: T, new: T) -> Result<T, T>\nx.fetch_add(v: T) -> T   (also fetch_sub, fetch_and, fetch_or, fetch_xor, fetch_max, fetch_min)",
        doc: "Atomic operations on the integer `x`: a `shared var` (or an element of a shared array), or what a pointer `x` points to (`*T`; a `*raw T` in `unsafe`; only `load` through a `*const T`). Each `fetch_` operation stores the result of the operation on the old value and `v`, and gives the old value; `swap` stores `v` and gives the old value; `compare_exchange` stores `new` only if the value is `current`, giving `Ok(previous)` if it did and `Err(actual)` if it didn't. All are sequentially consistent.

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
