Zeroed memory on the heap: one `T`, owned by a `box T`, or `n` elements, owned by a `box []T`. The first argument is a type. It is dropped (freed) at the end of its scope; `free` or `drop` gives it back earlier. Of a type with a `Drop`, the new value is all zero, which its `Drop` is never given: it runs once a field holds something not zero (no warning says so, nor does a checked build).

```kl
struct Point { x: i64, y: i64 }

fn main() {
    var p = alloc(Point);
    p.x = 3;
    var xs = alloc([]u8, 4);
    xs[0] = 7;
    print(p.x + xs[0] as i64, "\n");
}
```