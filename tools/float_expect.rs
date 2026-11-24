// The expected output of milestone N's tests that compare with Rust: the
// `// out:` lines of tests/run/float_exact.kl, float_text.kl and
// float_text_many.kl, computed with Rust's own f64 arithmetic and
// formatting (the Kl programs compute the same hashes); and the whole of
// tests/run/float_fold.kl (milestone N's review), constants klc folds,
// with their hashes:
//
//     rustc -O tools/float_expect.rs -o float_expect
//     ./float_expect exact | text 200 | text 20000
//     ./float_expect fold > tests/run/float_fold.kl && klc fmt tests/run/float_fold.kl
//
// The values of float_exact.kl are its VALS, INTS and UINTS.

fn canon(x: f64) -> u64 { if x.is_nan() { 0x7FF8000000000000 } else { x.to_bits() } }
/// FNV-1a over v's eight bytes (word-wise, two differences in the same bit,
/// such as two sign bits, would cancel).
fn mix(h: u64, v: u64) -> u64 { (0..8).fold(h, |h, k| (h ^ ((v >> (8 * k)) & 0xff)).wrapping_mul(0x100000001b3)) }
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

/// A Kl literal of x (a constant expression).
fn kl_lit(x: f64) -> String {
    if x.is_nan() { return "f64.NAN".into(); }
    if x.is_infinite() { return if x > 0.0 { "f64.INFINITY".into() } else { "-f64.INFINITY".into() }; }
    let r = format!("{x:?}");
    if r.contains('e') && !r.split('e').next().unwrap().contains('.') { r } else if r.contains('.') { r } else { format!("{r}.0") }
}

/// tests/run/float_fold.kl: f64 constants klc folds (check.rs fold_const,
/// fold_f64, f64_to_int) through named constants, against Rust's run-time
/// operations: the arithmetic (a NaN result is f64.NAN's bits), the
/// comparisons, negation (a sign flip, -0.0 for 0.0), `as` to every
/// integer type (saturating) and to f64 from every integer type (u64
/// above 2^63 too).
fn fold() {
    let vals: Vec<f64> = vec![0.0, -0.0, 5e-324, -5e-324, f64::MIN_POSITIVE, 1e-310, 1.0, -1.0, 0.5, 1.5, -2.5, 3.0, 0.1, 1.0 / 3.0, 1e300, -1e300, f64::MAX,
        f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 9007199254740992.0, 4503599627370495.5, 9223372036854775808.0, 18446744073709551616.0, -9223372036854775808.0,
        9223372036854774784.0, 18446744073709549568.0, 255.9, -128.9, 2147483647.9, 4294967295.5, 1e19, -1e19, 7.0, -7.5];
    let n = vals.len();
    // The binary operations on a smaller set (every pair: the file stays
    // small enough for the language server's every-position test), named
    // A, B, ...: zeros, a subnormal, ones, a tie, MAX, the infinities, NaN.
    let bvals: Vec<f64> = vec![0.0, -0.0, 5e-324, 1.0, -1.0, 0.5, -2.5, 0.1, 1e300, f64::MAX, f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let bn = bvals.len();
    let bname = |i: usize| ((b'A' + i as u8) as char).to_string();
    let ints = ["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64"];
    let ivals: Vec<i128> = vec![0, 1, -1, 127, -128, 255, 32767, -32768, 65535, (1 << 31) - 1, -(1 << 31), (1 << 32) - 1, (1 << 53) + 1, (1 << 53) + 3, -((1 << 53) + 1),
        (1 << 63) - 1, -(1 << 63), (1 << 62) + 513, (1 << 64) - 1, (1 << 63) + 1025, (1 << 63) + 1024, (1 << 64) - 1025, (1 << 64) - 1024];
    let range = |t: &str| -> (i128, i128) { let b: u32 = t[1..].parse().unwrap(); if t.starts_with('i') { (-(1i128 << (b - 1)), (1i128 << (b - 1)) - 1) } else { (0, (1i128 << b) - 1) } };
    let mut p = String::new();
    p += "// Milestone N's review (N5): f64 constants klc folds (check.rs fold_const,\n";
    p += "// fold_f64, f64_to_int) give Rust's values: arithmetic (a NaN result is\n";
    p += "// f64.NAN's bits, whatever NaN the compiler's machine makes), the six\n";
    p += "// comparisons, `-` (a sign flip: -V0 is -0.0), `as` to each integer type\n";
    p += "// (toward zero, saturating, NaN to 0) and to f64 from each (u64 above\n";
    p += "// 2^63 too), all through named constants. Each line hashes one table\n";
    p += "// (FNV-1a of the bits); written by `tools/float_expect.rs fold`, which\n";
    p += "// computes the hashes with Rust's run-time operations.\n";
    for (i, &x) in vals.iter().enumerate() { p += &format!("let V{i}: f64 = {};\n", kl_lit(x)); }
    for (i, &x) in bvals.iter().enumerate() { p += &format!("let {}: f64 = {};\n", bname(i), kl_lit(x)); }
    let mut consts: Vec<(String, &str, i128)> = Vec::new();
    for t in ints { let (lo, hi) = range(t); for &v in &ivals { if lo <= v && v <= hi { consts.push((format!("{}_{}{}", t.to_uppercase(), v.unsigned_abs(), if v < 0 { "N" } else { "" }), t, v)); } } }
    for (name, t, v) in &consts { p += &format!("let {name}: {t} = {v};\n"); }
    let ops: [(&str, &str, fn(f64, f64) -> f64); 5] = [("ADD", "+", |a, b| a + b), ("SUB", "-", |a, b| a - b), ("MUL", "*", |a, b| a * b), ("DIV", "/", |a, b| a / b), ("REM", "%", |a, b| a % b)];
    let cmps: [(&str, &str, fn(f64, f64) -> bool); 6] = [("EQ", "==", |a, b| a == b), ("NE", "!=", |a, b| a != b), ("LT", "<", |a, b| a < b), ("LE", "<=", |a, b| a <= b), ("GT", ">", |a, b| a > b), ("GE", ">=", |a, b| a >= b)];
    let mut out: Vec<(String, u64)> = Vec::new();
    let mut main = String::new();
    for (name, op, f) in &ops {
        let es: Vec<String> = (0..bn).flat_map(|i| (0..bn).map(move |j| (i, j))).map(|(i, j)| format!("{} {op} {}", bname(i), bname(j))).collect();
        p += &format!("let {name}: [{}]f64 = [{}];\n", es.len(), es.join(", "));
        let mut h = H0; for i in 0..bn { for j in 0..bn { h = mix(h, canon(f(bvals[i], bvals[j]))); } }
        out.push((name.to_lowercase(), h));
        main += &format!("    print(\"{}\", \" \", hf({name}[..]), \"\\n\");\n", name.to_lowercase());
    }
    for (name, op, f) in &cmps {
        let es: Vec<String> = (0..bn).flat_map(|i| (0..bn).map(move |j| (i, j))).map(|(i, j)| format!("{} {op} {}", bname(i), bname(j))).collect();
        p += &format!("let {name}: [{}]bool = [{}];\n", es.len(), es.join(", "));
        let mut h = H0; for i in 0..bn { for j in 0..bn { h = mix(h, f(bvals[i], bvals[j]) as u64); } }
        out.push((name.to_lowercase(), h));
        main += &format!("    print(\"{}\", \" \", hb({name}[..]), \"\\n\");\n", name.to_lowercase());
    }
    {
        let es: Vec<String> = (0..n).map(|i| format!("-V{i}")).collect();
        p += &format!("let NEG: [{n}]f64 = [{}];\n", es.join(", "));
        let mut h = H0; for i in 0..n { h = mix(h, (-vals[i]).to_bits()); }
        out.push(("neg".into(), h));
        main += "    print(\"neg \", hf(NEG[..]), \"\\n\");\n";
    }
    let cast: [fn(f64) -> u64; 8] = [|x| x as i8 as u64, |x| x as i16 as u64, |x| x as i32 as u64, |x| x as i64 as u64, |x| x as u8 as u64, |x| x as u16 as u64, |x| x as u32 as u64, |x| x as u64];
    for (t, f) in ints.iter().zip(cast) {
        let wide = if t.starts_with('i') { "i64" } else { "u64" };
        let es: Vec<String> = (0..n).map(|i| format!("V{i} as {t} as {wide}")).collect();
        let name = format!("AS_{}", t.to_uppercase());
        p += &format!("let {name}: [{n}]{wide} = [{}];\n", es.join(", "));
        let mut h = H0; for i in 0..n { h = mix(h, f(vals[i])); }
        out.push((format!("as {t}"), h));
        main += &format!("    print(\"as {t} \", h{wide}({name}[..]), \"\\n\");\n");
    }
    {
        let mut es: Vec<String> = consts.iter().map(|(name, _, _)| format!("{name} as f64")).collect();
        let mut h = H0;
        for (_, t, v) in &consts {
            let x = match *t { "i8" => *v as i8 as f64, "i16" => *v as i16 as f64, "i32" => *v as i32 as f64, "i64" => *v as i64 as f64, "u8" => *v as u8 as f64, "u16" => *v as u16 as f64, "u32" => *v as u32 as f64, _ => *v as u64 as f64 };
            h = mix(h, x.to_bits());
        }
        for &v in &ivals { if v >= 1 << 63 { es.push(format!("({v} as u64) as f64")); h = mix(h, (v as u64 as f64).to_bits()); } }
        p += &format!("let TO_F64: [{}]f64 = [{}];\n", es.len(), es.join(", "));
        out.push(("to f64".into(), h));
        main += "    print(\"to f64 \", hf(TO_F64[..]), \"\\n\");\n";
    }
    p += "let H0: u64 = 0xcbf29ce484222325;\n\n/// FNV-1a over v's eight bytes (a difference in one bit of two values\n/// doesn't cancel).\nfn mix(h: u64, v: u64) -> u64 {\n    var x = h;\n    var s: u64 = 0;\n    while s < 64 {\n        x = (x ^ ((v >> s) & 0xFF)) * 0x100000001b3;\n        s += 8;\n    }\n    x\n}\n\n";
    p += "/// The raw bits: a folded NaN must be f64.NAN's.\nfn hf(a: []const f64) -> u64 {\n    var h = H0;\n    for x in a {\n        h = mix(h, x.to_bits());\n    }\n    h\n}\n\n";
    p += "fn hb(a: []const bool) -> u64 {\n    var h = H0;\n    for x in a {\n        h = mix(h, if x { 1 } else { 0 });\n    }\n    h\n}\n\n";
    p += "fn hi64(a: []const i64) -> u64 {\n    var h = H0;\n    for x in a {\n        h = mix(h, x as u64);\n    }\n    h\n}\n\n";
    p += "fn hu64(a: []const u64) -> u64 {\n    var h = H0;\n    for x in a {\n        h = mix(h, x);\n    }\n    h\n}\n\n";
    p += &format!("fn main() {{\n{main}}}\n\n");
    for (name, h) in &out { p += &format!("// out: {name} {h}\n"); }
    print!("{p}");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("exact") => exact(),
        Some("text") => text(a[2].parse().unwrap()),
        Some("fold") => fold(),
        _ => eprintln!("usage: float_expect exact | text N | fold"),
    }
}
