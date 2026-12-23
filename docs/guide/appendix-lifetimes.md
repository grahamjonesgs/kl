# Appendix A. Lifetimes, rarely needed

Most programs never need this. You need it when a function's result may
view one of several parameters, when a method stores a view through `self`
or through a pointer, when a struct views two texts that live for different
times, or when a generic struct keeps a closure that views a variable.
What is here is complete and stable, but **frozen**: no new lifetime
features are planned, only fixes where klc accepts what it shouldn't.
Borrowing, the one-input rule and view structs with their one mark are in
[chapter 6](06-ownership-and-borrowing.md), and are all most programs use.

## Lifetimes

Most functions need no lifetime written: [the one-input
rule](06-ownership-and-borrowing.md#returning-views-the-one-input-rule) says
what a result views, and a method of a view struct returns what the
struct holds when its body does. Where a signature says more than the
rule can, it names **lifetimes**, as Rust does.

### What a lifetime is here

A view carries **loans**: the borrows of what it views, which stay in
force while the view is in use. A lifetime names a set of those loans in a
signature. A parameter `x: str<'a>` says that what `x` views is borrowed
for `'a`, and a result `-> str<'a>` says that the result keeps borrowed
what the arguments of lifetime `'a` view, and nothing else. The caller
works out the borrows from the signature alone, and the body is checked
against it: the result may be made only from views of lifetime `'a` (or
one that outlives it), or be static.

### Where one is written

A lifetime is declared in the generics of a function (`fn f<'a, 'b: 'a>`;
lifetimes come first, before the type parameters; `'b: 'a` says `'b`
outlives `'a`) or of a struct or enum (`struct Lexer<'a>`), and written
at a view:

```text
*'a T    *'a const T    []'a T    []'a const T      after the sigil
str<'a>    Lexer<'a>                                  as an argument
'static                                               lives as long as the program
'_                                                    the same as writing none
```

`T: 'a` among a function's bounds is read and ignored. A lifetime is
written in the signatures of functions and of inherent methods, and in the
fields and `impl` of the struct that declares it; in a body, lifetimes are
worked out, and `'_` there means nothing.

A result of lifetime `'a` may view what any parameter of lifetime `'a`
views, so a function may return a view of one of two parameters:

```kl
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> {
    if x.len >= y.len { x } else { y }
}

fn first<'a>(x: str<'a>, sep: str) -> str<'a> {
    var i = 0;
    while i < x.len && x[i] != sep[0] { i += 1; }
    x[..i]
}

fn main() {
    let a = format("alpha,beta");
    var w = "";
    {
        let sep = format(",");
        w = first(a[..], sep[..]);          // views `a` only: `sep` may go
    }
    let b = format("gamma");
    print(longest(w, b[..]), " ", w, "\n");
}
```
```text output
alpha alpha
```

Each caller keeps borrowed what the result's lifetime names: `longest`'s
result keeps both arguments, `first`'s only the first. As in Rust, the
caller of `longest` can't use the result after either argument is gone:

```kl fail
fn longest<'a>(x: str<'a>, y: str<'a>) -> str<'a> {
    if x.len >= y.len { x } else { y }
}

fn main() {
    let a = format("aaa");
    var r = "";
    {
        let b = format("b");
        r = longest(a[..], b[..]);
    }
    print(r, "\n");
}
```
```text error
error: `b` is dropped here, at the end of its block, while a view of it is in use
note: and used here, later
```

A lifetime written `'b: 'a` outlives `'a`, so a view of lifetime `'b` may
be returned where `'a` is wanted:

```kl
fn first_or<'a, 'b: 'a>(x: str<'a>, y: str<'b>) -> str<'a> {
    if x.len > 0 { x } else { y }
}

fn main() {
    let a = format("");
    print(first_or(a[..], "fallback"), "\n");
}
```
```text output
fallback
```

### Lifetimes of view structs

A view struct has one lifetime, `'a`, declared after its name (or two:
"Two lifetimes", below). Its fields
may name it (`str<'a>`), and a use of the struct may name it too:
`Lexer<'a>`. A function that names the struct's lifetime in its result
returns what the lexer holds, not the lexer itself, so the lexer may
advance while the result is in use:

```kl
struct Lexer<'a> { src: str, pos: i64 }

fn src_of<'a>(lx: *const Lexer<'a>, other: str) -> str<'a> {
    lx.src
}

fn advance(lx: *Lexer) {
    lx.pos += 1;
}

fn main() {
    let text = format("abc");
    var lx = Lexer { src: text[..], pos: 0 };
    let other = format("zzz");
    let s = src_of(&lx, other[..]);         // views `text`, not `lx`, not `other`
    advance(&lx);
    print(s, " ", lx.pos, "\n");
}
```
```text output
abc 1
```

In `impl Lexer` the struct's lifetime is bound already, and its methods may
name it; `impl<'a> Lexer<'a>` says the same, as in Rust:

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl<'a> Lexer<'a> {
    fn new(src: str<'a>) -> Lexer<'a> { Lexer { src: src, pos: 0 } }

    fn word(var self) -> str<'a> {
        let s = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' { self.pos += 1; }
        let w = self.src[s..self.pos];
        if self.pos < self.src.len { self.pos += 1; }
        w
    }
}

var KEPT: [dyn]str = [];

fn keep(name: str<'static>) {
    KEPT.push(name);
}

fn main() {
    let text = format("one two");
    var lx = Lexer.new(text[..]);
    let a = lx.word();
    let b = lx.word();                      // `a` lives on: it views `text`
    print(a, "+", b, "\n");
    keep("constant");
    print(KEPT[0], "\n");
    KEPT = [];
}
```
```text output
one+two
constant
```

`'static` is the lifetime of what lives as long as the program (string
literals, constants). A `str<'static>` parameter may be kept in a global,
and its callers may pass only static text:

```kl fail
var KEPT: [dyn]str = [];

fn keep(name: str<'static>) {
    KEPT.push(name);
}

fn main() {
    let s = format("a");
    keep(s[..]);
}
```
```text error
error: can't store this str in `keep`'s `'static` parameter `name`: it views a String's bytes, which may not live as long
```

A written `'static` is read on a whole `str` parameter, which the body
may keep, as above. On a view struct's lifetime (`*const Lexer<'static>`)
it binds the callers, who must pass a struct holding only static text, and
lets the result be `'static`: it outlives the struct.

```kl
struct Lexer<'a> { src: str, pos: i64 }

fn source(l: *const Lexer<'static>) -> str<'static> {
    l.src
}

fn main() {
    var s = "";
    {
        let l = Lexer { src: "static text", pos: 0 };
        s = source(&l);                    // `l` may go: `s` views static text
    }
    print(s, "\n");
}
```
```text output
static text
```

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

fn source(l: *const Lexer<'static>) -> str<'static> {
    l.src
}

fn main() {
    let t = format("not static");
    let l = Lexer { src: t[..], pos: 0 };
    print(source(&l), "\n");
}
```
```text error
error: what `source`'s parameter `l` holds is `'static`, but this holds a view of `t[..]`, which may not live that long
```

The body itself still treats what the struct holds as a parameter's, as
it does the text in an `Option` or a tuple parameter
(`Option<str<'static>>`): `KEPT.push(l.src)` is refused ("it views the
text `l` holds, which may not live as long"); return it as a `str<'static>`
and let the caller keep it. A function with a `'static` parameter can't
be a function value, nor a global's or a constant's (`fn(str)` can't say
`'static`): call it, or wrap it in a closure.

### Two lifetimes

A struct or enum may declare two lifetimes, for views that live for
different times: a parser's input text and the output it writes to, a
record's name and its data. Each view a field holds is written with one
of them. A function or method that reads one part names the lifetime it
returns, and what it returns may outlive the other part's text:

```kl
struct Two<'a, 'b> { x: str<'a>, y: str<'b> }

fn first<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {
    t.x
}

fn main() {
    let long = format("kept");
    var r = "";
    {
        let short = format("gone");
        let t = Two { x: long[..], y: short[..] };
        r = first(&t);                      // `r` views `long` only
        print(t.y, " ");
    }
    print(r, "\n");                         // `short` is gone; `r` is fine
}
```
```text output
gone kept
```

A local's part is read the same way (`r = t.x` above views `long` only),
and so is a part of a constructor's or a method's result (`fn mk<'a,
'b>(x: str<'a>, y: str<'b>) -> Two<'a, 'b>`, `fn flip(self) -> Two<'b,
'a>`). Each lifetime is checked apart: a function can't return the `'b`
part where it promised `'a`, unless it declares `'b: 'a`:

```kl fail
struct Two<'a, 'b> { x: str<'a>, y: str<'b> }

fn first<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a> {
    t.y
}

fn main() {
    let t = Two { x: "x", y: "y" };
    print(first(&t), "\n");
}
```
```text error
error: `first` returns a view of `t.y`, which lives for `'b`, but its result lives for `'a`
```

The message names every part of the lifetime (`t.{y, z}` when two fields
are `'b`): a lifetime covers all of them.

A use writes both lifetimes, or none (`Two`, `*const Two`: each gets one of
its own); `impl<'a, 'b> Two<'a, 'b>` and `impl Two` name them for the
methods, and `impl<'p, 'q> Two<'q, 'p>` binds them by position. With
nothing written, a function returning a view of a two-lifetime struct must
say which one (`fn x_of(t: *const Two) -> str` is refused: write `fn
x_of<'a, 'b>(t: *const Two<'a, 'b>) -> str<'a>`). A method returning a
view with nothing written returns the receiver's own, as in Rust, so the
receiver stays borrowed while the result is in use. A trait's method (an
`impl Show for Two`) takes no lifetime: its result views all the receiver
holds, of both lifetimes.

What a local holds follows what is stored in it, part by part. After `let
tmp = v.x; v.x = v.y; v.y = tmp;`, `v.y` holds what `v.x` held, and a read
of `v.y` holds only that. Rust gives each field one lifetime for good, so
it refuses a read of `v.y` after `v.x`'s old text is gone; Kl accepts it.
The same program with a struct of one lifetime, or a tuple, is refused by
Kl too: those are read whole, all their views at once.

Each part of such a struct holds views of one lifetime, or is split by
value into parts that do (fields, tuple elements, a nested struct's or
enum's parts); each lifetime is written on some view. These aren't in Kl
yet, and are refused where they are written:
- a third lifetime, or a bound between the two (`struct P<'a, 'b: 'a>`);
- a part holding both lifetimes in one place: a view of a struct with
  another lifetime (`lx: *'p Lexer<'a>`), an owner or `Option` of a
  two-lifetime struct; so a parser keeping its nodes in an arena, `arena:
  *'b [dyn]Node<'a>`, waits for a later version;
- `impl<'a> Two<'a, 'a>`, and a lifetime in an associated type of a
  two-lifetime struct's trait `impl`;
- `-> Self` in an `impl<'a, 'b>` whose parameters have both: write `->
  Two<'a, 'b>`.

A two-lifetime struct inside a tuple, an `Option` or an owner given to a
function is checked whole: what is read out of it lives only as long as
both lifetimes. A function returning a view of one (`-> *'v const Two<'a,
'b>`) isn't accepted yet, as with one lifetime: its result would have to
live for `'v`, `'a` and `'b` at once. Through a view (`var self`), a part may take another part's
view of the same lifetime (`self.a = self.b`), never one of the other
lifetime.

### What an unwritten lifetime means

Where no lifetime is written (or `'_` is), the compiler gives one. Each
parameter has a lifetime for its own value, and, when it is a view of a
view struct (`*const Lexer`), one more for what that struct holds. The
result's lifetime is chosen like this:

| the signature | the result's lifetime |
| --- | --- |
| one parameter could be viewed (the one-input rule) | that parameter's |
| the same, and it is a view of a view struct whose held views the body returns | the struct's (what it holds), so the struct may change while the result lives |
| several could be viewed, one of them `self` of a method | `self`'s (Rust's third elision rule) |
| several could be viewed, none is the receiver | an error: name the lifetime |
| none could be viewed | `'static` (a `str` result must then be static) |
| a `str` behind a view, or in an array, a slice or a `[dyn]` | `'static` |
| `box dyn Tr` | `'static`, which may be written: `box dyn Tr + 'static`; in a body, inferred; `+ 'a` may be written on a parameter's or the result's (chapter 11) |

The first two rows are what a method of a view struct does without any
lifetime written: it returns what the struct holds when its body returns
only that, and views the struct otherwise. (Rust's elision always gives
the receiver's lifetime, so its twin of the next example is refused: `a`
would keep `lx` borrowed.)

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn new(src: str) -> Lexer { Lexer { src: src, pos: 0 } }

    fn word(var self) -> str {
        let s = self.pos;
        while self.pos < self.src.len && self.src[self.pos] != ' ' { self.pos += 1; }
        let w = self.src[s..self.pos];
        if self.pos < self.src.len { self.pos += 1; }
        w
    }
}

fn greeting() -> str { "hello" }

fn tail(x: str<'_>) -> str<'_> { x[1..] }

fn main() {
    let text = format("one two three");
    var lx = Lexer.new(text[..]);
    let a = lx.word();
    let b = lx.word();                      // `a` lives on: `word` returns what `src` holds
    print(a, "+", b, " ", tail(a), " ", greeting(), "\n");
}
```
```text output
one+two ne hello
```

### When to write one

- **Two parameters could be viewed** and the result views one of them, or
  both (`longest`): name the lifetime on the result and on the parameters.
  A method whose receiver is one of them needs none if the result views
  the receiver's; to return a view of another parameter, name it:

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn pick(self, other: str) -> str { other }
}

fn main() {}
```
```text error
error: `Lexer.pick` returns a view of what `other` views, but its result's elided lifetime is `self`'s
help: name the lifetime the result lives for, on `other` and the result
```

- **A result held through a parameter that isn't the receiver**
  (`src_of` above): name the struct's lifetime on the parameter and the
  result, since another parameter could be viewed too.
- **A `'static` parameter**, to keep it in a global (`keep` above).

### The messages

With two candidates and no lifetime written, the compiler asks for one,
and shows the signature it would take:

```kl fail
fn pick(x: str, y: str) -> str {
    x
}

fn main() {}
```
```text error
error: `pick` returns a view (str), but has 2 view parameters it could view (`x`, `y`): callers couldn't tell which one the result views
help: or name the lifetime the result lives for, on the result and on the parameters it may view: `fn pick<'a>(x: str<'a>, y: str<'a>) -> str<'a>`
```

Returning a view the signature doesn't allow is an error in the body, with
the lifetimes as the compiler numbers the unwritten ones (`'1`, `'2`, by
parameter):

```kl fail
fn pick<'a>(x: str<'a>, y: str) -> str<'a> {
    y
}

fn main() {}
```
```text error
error: `pick` returns a view of what `y` views, which lives for `'1`, but its result lives for `'a`
help: give `y` the result's lifetime, or declare that its lifetime outlives the result's (`'b: 'a`)
```

A lifetime a signature uses is declared in its generics:

```kl fail
fn pick(x: str<'a>) -> str<'a> {
    x
}

fn main() {}
```
```text error
error: `'a` isn't declared: add it to the function's generics, `fn pick<'a>`
```

### Setters

A method may store another value's views through `self` when the value's
lifetime outlives what `self` holds: name it with the struct's lifetime,
as Rust does.

```kl
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn reset(var self, text: str<'a>) { self.src = text; self.pos = 0; }
}

fn main() {
    let a = format("first");
    let b = format("second");
    var lx = Lexer { src: a[..], pos: 0 };
    lx.reset(b[..]);
    print(lx.src, "\n");
}
```
```text output
second
```

The call keeps `lx` holding `b`'s view as well as `a`'s, so neither may
change or go while `lx` is used:

```kl fail
struct Lexer<'a> { src: str, pos: i64 }

impl Lexer {
    fn reset(var self, text: str<'a>) { self.src = text; self.pos = 0; }
}

fn main() {
    let a = format("first");
    var lx = Lexer { src: a[..], pos: 0 };
    {
        let b = format("second");
        lx.reset(b[..]);
    }
    print(lx.src, "\n");
}
```
```text error
error: `b` is dropped here, at the end of its block, while a view of it is in use
```

A parameter whose lifetime is elided (`text: str`) can't be stored there:
its lifetime isn't known to outlive `'a`. The same holds for a free
function (`fn put<'a>(l: *Lexer<'a>, t: str<'a>)`), for one storing a
writable view (`t: *'a [dyn]i64`), for a store across a two-lifetime
struct's lifetimes under a bound (`'b: 'a`), and for a push through a
view of an owner (`w: *[dyn]Word<'a>`). Nothing marks such a function: the
compiler finds the store, and a caller assumes the function may store
any argument whose lifetime outlives the place, as Rust's signature says
(hover shows it). Such a function is called only directly: not through a
function value, and not from a closure or a trait's method on what they
capture or receive. A store through a local view (`let q = &lx; q.src =
t[..]`) is followed in the same function.

### Pointers to views

`&x` of a `str` variable, of a view struct's `str` or `Option` field, of
a tuple, `Option` or `Result` variable holding read-only views, or of a
read-only view variable (`&p`, `p: *const [dyn]i64`) is a view of a view:
what it points to holds views, and a store through it is followed as a
setter's is. A function takes one where its signature names the lifetime
of what it points to (`*str<'a>`):

```kl
fn bump<'a>(p: *str<'a>) { *p = (*p)[1..]; }

fn main() {
    let t = format("abc");
    var x = t[..];
    bump(&x);
    print(x, "\n");
}
```
```text output
bc
```

Such a view goes only where that lifetime is followed: it can be read
through (`*q`), reborrowed (`&*q` is one too), kept in a local whose type
isn't written, given to a direct call whose parameter names the
lifetime, and returned where the result names it. `swap(&a, &b)` of two
variables exchanges their texts and what they view. It can't be captured
by a closure, put in a tuple, `Option` or struct, given to a function
value, a `dyn` call or a parameter whose `str` is `'static` (`fn keep(p:
*str)`), be a `break` value, or be cast to a raw pointer:

```kl fail
fn keep(p: *str) {}

fn main() {
    var x: str = "a";
    keep(&x);
}
```
```text error
error: this view is a view of a variable's text or views (plan §38.35, F8): it can go only to a function that names its lifetime (`p: *str<'a>`), and this parameter's doesn't
```

A view of static storage (`&ws[0]` of a `[dyn]str`, a plain struct's
field, a global) can't go where text may be stored through it
(`fn put<'a>(p: *str<'a>, ..)`), nor be mixed with such views in one
variable or `swap`. Such a lifetime is only at the top of a parameter or
the result: `(*str<'a>, i64)` is "not yet", and so is a pointer to a
writable view (`**[dyn]i64`).

Not yet, where Rust takes them: `swap(q, r)` or `take(q)` through such
views kept in variables or parameters (swap the variables themselves:
`swap(&a, &b)`); a local whose type is written (`let p: *str = &x;`: a
written `*str` in a body points to static text; leave the type out); a
function that gives back its parameter (`fn id<'a, 'b>(p: *'b str<'a>)
-> *'b str<'a> { p }`), as for view structs; and a function whose
signature names such a lifetime as a function value (`let g = bump;`):
call it directly.

### Not yet

This version takes one or two lifetimes per struct or enum, and the forms
below are refused with a message that says they aren't there yet. Each is
a known limitation, not a rule.

- Three lifetimes in a struct or enum, and two in one place (above):

```kl fail
struct Three<'a, 'b, 'c> { x: str<'a>, y: str<'b>, z: str<'c> }

fn main() {}
```
```text error
error: `'c` is a third lifetime: a struct or enum with more than two lifetimes isn't in Kl yet
```

- Lifetimes in a trait's methods; `+ 'a` on a trait object anywhere but
  at the top of a function's parameter or result (a field's, an
  `Option<box dyn Tr + 'a>`, a generic function's):

```kl fail
trait Tr {
    fn f<'a>(self, x: str<'a>) -> str<'a>;
}

fn main() {}
```
```text error
error: `'a` on a trait's method: Kl doesn't take a lifetime there yet
```

- A written lifetime on a `str` kept in storage (`[dyn]str<'a>`, or `*str<'a>`
  inside a tuple or a field): such a `str` is static.

```kl fail
fn f<'a>(x: (*str<'a>, i64)) {}

fn main() {}
```
```text error
error: `'a` on a `str` kept in storage: Kl doesn't take a lifetime there yet
```

- A lifetime in a global's type, in a `fn` type, in a `where` clause's
  type or a bound's arguments (`where *'a const T: Copy`), and `'static` in
  a struct's field; a bound `'x: 'static` (write `'static` instead).
- A store into a parameter's target in a trait's method, a closure or an
  `export fn`, and a function value of a setter (above).
- A store through a `for` loop's view of an owner's elements (a setter's
  `x.set(t)`, or `x.f = t`): the next element's view is made through the
  stored view, and klc can't tell the elements apart. Index the owner
  instead: `for i in 0..xs.len { xs[i].set(t); }`.
- A value a call computes stored by a setter (`p.f = pick(t, u)`): store
  one of the parameters' own views, or a copy of one.

Some forms are errors outright: a lifetime on a `box` or a raw pointer.

A `where` clause takes a type parameter's lifetime bound as the generics
do: `where T: 'a` is read and ignored, as `T: 'a` is (its lifetime must be
declared):

```kl
fn first<'a, T>(xs: []'a const T) -> *'a const T where T: 'a + Ord {
    &xs[0]
}

fn main() {
    let xs = [3, 1];
    print(*first(xs[..]), "\n");
}
```
```text output
3
```

A bound between lifetimes is written in the generics (`fn pick<'a, 'b:
'a>`), not in a `where` clause, where the parser expects a type:

```kl fail
fn pick<'a, 'b>(x: str<'a>, y: str<'b>) -> str<'a> where 'b: 'a {
    y
}

fn main() {}
```
```text error
error: expected a type, found label `'b`
```

## Views that hold closures

A generic struct or enum holding a view closure is a view too: an
iterator adapter (`(0..n).map(|x| x * scale)`, chapter 12), a `Button<F>`
of your own given a closure that views a `var`. It is one view with the
loans of all it holds, as a tuple is: while it may be used, what its
closures view can't change but as they change it; its fields that hold
views are checked apart where it is made, as a tuple's elements are; and a
view of it (`&b`, or a method's `var self`) carries its loans. So a method
may call the closure it holds, and may even replace it through the view,
with a value of the same type (which holds the same views):

```kl
struct Button<F> { on_press: F, presses: i64 }

impl<F: FnMut(i64)> Button<F> {
    fn press(var self, by: i64) {
        self.presses += 1;
        self.on_press(by);
    }
}

fn main() {
    var total = 0;
    var b = Button { on_press: |by: i64| total += by, presses: 0 };
    b.press(2);
    b.press(3);
    let n = b.presses;           // `b`'s last use
    print(n, " ", total, "\n");  // `total` may be read now
}
```
```text output
2 5
```

Such a value lives where views live, never in a field of a declared
struct, an array, a `box` or a global. It may own too: an adapter over
`v.into_iter()` owns the array, is moved and dropped as an owner, and its
loans are a view's; its drop doesn't use the views it holds, so they may
change after its last use, before its scope ends. Every iterator is an
owner (it moves, chapter 12), so a tuple, an `Option`, a `Result` or a
closure can't hold an adapter holding a view (the mixed rule of
[closures](06-ownership-and-borrowing.md#closures)); one
that owns nothing, a `Button` of a closure, they may.

A value of such a type carries the loans of every closure type it holds,
whatever it holds now: a `Slot<F> { o: Option<F> }` set to `Slot { o:
None }` still carries the loans of its closure type's last evaluation, as
Rust's lifetimes in a type do, so filling it again through a view can't
hide a loan.
