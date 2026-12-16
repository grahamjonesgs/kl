C strings and C's heap, for calling C (`extern fn`): `use c;`.

A Kl str is a pointer and a length, and isn't NUL-terminated; a C string
is a pointer to bytes ending at the first NUL. `c.string` makes an owned
copy with the NUL that C wants, `c.ptr` the pointer to give C, `c.str`
(an `unsafe fn`) a view of a string C gives back, and `c.str_in` the
string in a buffer Kl holds, bounded by it. `c.malloc` and `c.free` are
C's heap, for memory C gives or takes. It works on every target:
```kl
use c;
extern fn puts(s: *const u8) -> i32;
fn main() {
    let s = c.string("hello");
    // (`s` is dropped, freeing the copy, at the end of `main`.)
    unsafe { puts(c.ptr(s)); }
}
```
(`strlen` comes from the C library: glibc or musl under Linux, picolibc on bare metal.)