// The expected output of milestone N's tests that compare with Rust: the
// `// out:` lines of tests/run/float_exact.kl, float_text.kl and
// float_text_many.kl, computed with Rust's own f64 arithmetic and
// formatting (the Kl programs compute the same hashes).
//
//     rustc -O tools/float_expect.rs -o float_expect
//     ./float_expect exact | text 200 | text 20000
//
// The values of float_exact.kl are its VALS, INTS and UINTS.

fn canon(x: f64) -> u64 { if x.is_nan() { 0x7FF8000000000000 } else { x.to_bits() } }
fn mix(h: u64, v: u64) -> u64 { (h ^ v).wrapping_mul(0x100000001b3) }
const H0: u64 = 0xcbf29ce484222325;
fn kmin(a: f64, b: f64) -> f64 { if a.is_nan() { return b } if b.is_nan() { return a } if a < b { a } else if b < a { b } else { f64::from_bits(a.to_bits() | b.to_bits()) } }
fn kmax(a: f64, b: f64) -> f64 { if a.is_nan() { return b } if b.is_nan() { return a } if a > b { a } else if b > a { b } else { f64::from_bits(a.to_bits() & b.to_bits()) } }
fn powi(mut a: f64, mut b: i32) -> f64 { let recip = b < 0; let mut r = 1.0; loop { if b & 1 != 0 { r *= a; } b /= 2; if b == 0 { break; } a *= a; } if recip { 1.0 / r } else { r } }
fn signum(x: f64) -> f64 { if x.is_nan() { f64::NAN } else { 1.0f64.copysign(x) } }
fn exact() {
    let vals: Vec<f64> = vec![0.0, -0.0, 5e-324, -5e-324, f64::from_bits(0x000FFFFFFFFFFFFF), f64::MIN_POSITIVE, -f64::MIN_POSITIVE, 1.0, -1.0, 0.5, 1.5, 2.5, -2.5, 3.0, 0.1, 1.0 / 3.0,
        4503599627370496.0, 9007199254740992.0, 9007199254740994.0, 4503599627370495.5, 1e300, -1e300, f64::MAX, -f64::MAX, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 123456.789, -0.7, 1e-310];
    let ints: Vec<i64> = vec![0, 1, -1, i64::MIN, i64::MAX, (1 << 53) + 1, (1 << 53) + 3, -((1 << 53) + 1), (1 << 62) + 512, (1 << 62) + 513, i32::MAX as i64, i32::MIN as i64];
    let uints: Vec<u64> = vec![u64::MAX, (1 << 63) + 1024, (1 << 63) + 1025, u64::MAX - 1024, u64::MAX - 1023, (1 << 53) + 1];
    let n = vals.len();
    let mut out: Vec<(String, u64)> = Vec::new();
    let pairs: Vec<(&str, fn(f64, f64) -> f64)> = vec![("add", |a, b| a + b), ("sub", |a, b| a - b), ("mul", |a, b| a * b), ("div", |a, b| a / b), ("rem", |a, b| a % b), ("min", kmin), ("max", kmax), ("copysign", |a, b| a.copysign(b))];
    for (name, f) in &pairs { let mut h = H0; for i in 0..n { for j in 0..n { h = mix(h, canon(f(vals[i], vals[j]))); } } out.push((name.to_string(), h)); }
    let cmps: Vec<(&str, fn(f64, f64) -> bool)> = vec![("eq", |a, b| a == b), ("ne", |a, b| a != b), ("lt", |a, b| a < b), ("le", |a, b| a <= b), ("gt", |a, b| a > b), ("ge", |a, b| a >= b)];
    for (name, f) in &cmps { let mut h = H0; for i in 0..n { for j in 0..n { h = mix(h, f(vals[i], vals[j]) as u64); } } out.push((name.to_string(), h)); }
    let ones: Vec<(&str, fn(f64) -> f64)> = vec![("neg", |a| -a), ("sqrt", f64::sqrt), ("floor", f64::floor), ("ceil", f64::ceil), ("round", f64::round), ("trunc", f64::trunc), ("fract", f64::fract), ("abs", f64::abs), ("signum", signum), ("clamp", |a| a.clamp(-1.5, 2.5)), ("to_degrees", f64::to_degrees), ("to_radians", f64::to_radians)];
    for (name, f) in &ones { let mut h = H0; for i in 0..n { h = mix(h, canon(f(vals[i]))); } out.push((name.to_string(), h)); }
    let preds: Vec<(&str, fn(f64) -> bool)> = vec![("is_nan", f64::is_nan), ("is_finite", f64::is_finite), ("is_infinite", f64::is_infinite), ("is_sign_negative", f64::is_sign_negative)];
    for (name, f) in &preds { let mut h = H0; for i in 0..n { h = mix(h, f(vals[i]) as u64); } out.push((name.to_string(), h)); }
    { let mut h = H0; for i in 0..n { for k in [-3, -1, 0, 1, 2, 3, 7, 64, -1075] { h = mix(h, canon(powi(vals[i], k))); } } out.push(("powi".into(), h)); }
    let casts: Vec<(&str, fn(f64) -> u64)> = vec![("i8", |x| x as i8 as u64), ("i16", |x| x as i16 as u64), ("i32", |x| x as i32 as u64), ("i64", |x| x as i64 as u64), ("u8", |x| x as u8 as u64), ("u16", |x| x as u16 as u64), ("u32", |x| x as u32 as u64), ("u64", |x| x as u64)];
    for (name, f) in &casts { let mut h = H0; for i in 0..n { h = mix(h, f(vals[i])); } out.push((format!("as {name}"), h)); }
    { let mut h = H0; for &v in &ints { h = mix(h, canon(v as f64)); h = mix(h, canon(v as i32 as f64)); h = mix(h, canon(v as u8 as f64)); } for &v in &uints { h = mix(h, canon(v as f64)); h = mix(h, canon(v as u32 as f64)); } out.push(("to f64".into(), h)); }
    for (name, h) in &out { println!("// out: {name} {h}"); }
}

fn mixb(h: u64, b: u8) -> u64 { (h ^ b as u64).wrapping_mul(0x100000001b3) }
fn hs(h: u64, s: &str) -> u64 { s.bytes().fold(h, mixb) }
fn text(n: i64) {
    let mut r: u64 = 0x2545F4914F6CDD1D;
    let (mut hd, mut hg, mut hf) = (0xcbf29ce484222325u64, 0xcbf29ce484222325u64, 0xcbf29ce484222325u64);
    for i in 0..n {
        r ^= r << 13; r ^= r >> 7; r ^= r << 17;
        let bits = match i % 4 { 0 => r, 1 => (r & 0x800FFFFFFFFFFFFF) | ((1023 + (r >> 52) % 64 - 32) << 52), 2 => r & 0x000FFFFFFFFFFFFF, _ => r % 2000001 };
        let x = if i % 4 == 3 { (bits as f64 - 1000000.0) / 1000.0 } else { f64::from_bits(bits) };
        hd = hs(hd, &format!("{}", x)); hd = mixb(hd, b'|');
        hg = hs(hg, &format!("{:?}", [x])); hg = mixb(hg, b'|');
        hf = hs(hf, &format!("{:.0}|{:.1}|{:.3}|{:.17}", x, x, x, x)); hf = mixb(hf, b'|');
    }
    for l in [format!("{n} values"), format!("display {hd}"), format!("debug {hg}"), format!("fixed {hf}"), "round trips 0 failed".to_string()] { println!("// out: {l}"); }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("exact") => exact(),
        Some("text") => text(a[2].parse().unwrap()),
        _ => eprintln!("usage: float_expect exact | text N"),
    }
}
