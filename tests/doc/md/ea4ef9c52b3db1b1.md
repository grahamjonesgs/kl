Writes each value in turn, with no separator and no newline: standard output under Linux, the UART on bare metal. A string at the top level is written as it is; any other value as it would be written in Kl, strings inside it quoted. It allocates nothing, so handlers may print.

```kl
struct Point { x: i64, y: i64 }

fn main() {
    let p = Point { x: 1, y: 2 };
    print("p = ", p, ", sum ", p.x + p.y, "\n");   // p = Point { x: 1, y: 2 }, sum 3
}
```