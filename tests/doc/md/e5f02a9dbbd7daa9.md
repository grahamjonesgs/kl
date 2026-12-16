`<`, `<=`, `>` and `>=` on two `T`s: integers, f64, bool (`false < true`, milestone W), strings, arrays, slices and `[dyn]` arrays of an integer type (in lexicographic order), and structs and enums that derive it (`#[derive(PartialOrd)]`) or implement it. Implies `PartialEq`.

Examples: `i64`, `u8`, `f64`, `bool`, `String`, `[4]u8`, `[dyn]i64` have it; `(i64, i64)`, `Option<i64>`, `[2]f64` don't.