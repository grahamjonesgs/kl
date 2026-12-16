Fixed-point numbers: `Fixed`, a signed Q16.16 number (Rust's `fixed`
crate's `I16F16`): 16 integer bits and 16 fractional ones, from -32768 to
32767.99998 in steps of 1/65536 (`Fixed.DELTA`).

Its arithmetic is the integers' (KlaussCPU has no floating-point unit:
klc's `f64` is software): `+` and `-` are an `i32`'s, `*` a 64-bit
product shifted right by 16 (rounding toward minus infinity), `/` the
dividend shifted left by 16 and divided (rounding toward zero; by zero it
panics, as an integer division does). Every operation wraps on overflow,
as Kl's integers do.

```kl
use fixed;

fn main() {
    let half = fixed.Fixed.ONE / 2;
    let x = fixed.Fixed.from(3) * half + fixed.Fixed.ONE;
    print(x, " ", x.to_bits(), "\n");
}
```