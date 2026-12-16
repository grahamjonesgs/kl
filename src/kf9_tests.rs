//! KF9 (SELF_HOSTING_PLAN §61): inputs the Fable review of klk found slow
//! in both compilers, each compiled to IR within a time limit.

use crate::target::{Mmio, Target};

/// `text` compiled to IR for x86_64-linux, on klc's own stack (as the
/// compiler runs: a chain of nested structs is laid out recursively), with
/// the seconds it took; the diagnostics on an error.
fn timed(text: String) -> (Result<String, String>, f64) {
    crate::on_klc_stack(move || {
        let t = std::time::Instant::now();
        let r = crate::driver::compile_to_ll(std::path::Path::new("t.kl"), Some(&text), Target::X86_64Linux, Mmio::Mock, false, false, false, false).map(|c| c.ll);
        (r, t.elapsed().as_secs_f64())
    })
    .unwrap()
}

/// (A debug build of klc is some ten times slower.)
fn limit() -> f64 {
    if cfg!(debug_assertions) { 20.0 } else { 2.0 }
}

/// C2: 6,000 structs each holding the one before, declared in order and
/// the other way round, and a ring of 6,000. The containment check
/// searched from each struct with a list of the visited ones (cubic: 4,000
/// took 16 s), and the size checks and the IR's layouts laid the chain out
/// again for each struct (quadratic: 20,000 took 60 s after the first
/// fix); now components (names.rs `Containment`) and one layout per
/// struct in each such loop (`types::layout_scope`).
#[test]
fn nested_structs_are_linear() {
    let n = 6000;
    let chain: String = (1..=n).map(|i| format!("struct S{i} {{ x: S{} }}\n", i - 1)).collect();
    let main = format!("fn main() {{ print(size_of(S{n}), \"\\n\"); }}\n");
    let back: String = (1..=n).rev().map(|i| format!("struct S{i} {{ x: S{} }}\n", i - 1)).collect();
    let ring: String = (0..n).map(|i| format!("struct R{i} {{ x: R{} }}\n", (i + 1) % n)).collect();
    for (what, text, ok) in [
        ("a chain", format!("struct S0 {{ x: i64 }}\n{chain}{main}"), true),
        ("a chain declared backwards", format!("{back}struct S0 {{ x: i64 }}\n{main}"), true),
        ("a ring", format!("{ring}fn main() {{}}\n"), false),
    ] {
        let (r, s) = timed(text);
        match (r, ok) {
            (Ok(_), true) => {}
            (Err(e), false) => {
                // One cycle, reported once, at its first struct.
                assert_eq!(e.matches("contains itself").count(), 1, "{what}: {e}");
                assert!(e.contains("struct `R0` contains itself"), "{what}: {e}");
            }
            (r, _) => panic!("{what}: {r:?}"),
        }
        assert!(s < limit(), "{what}: {s:.2} s");
    }
}

/// C3: a `match` of 12,000 literal arms, and one of 2,000 tuples of a
/// literal and an alternative, some guarded, with a repeat at the end. The
/// rows above each pattern were copied for it (quadratic copies: 8,000
/// arms took 2.6 s), and each literal gathered and sorted every row's ends;
/// now the rows are pushed and cut back, and one value isn't split.
#[test]
fn long_matches_are_quick() {
    let n = 12000;
    let arms: String = (0..n).map(|i| format!("        {i} => {},\n", i + 1)).collect();
    let tuples: String = (0..n / 6).map(|i| format!("        ({i}, 1 | 2){} => {i},\n", if i % 7 == 0 { " if x > 2" } else { "" })).collect();
    for (what, text, ok) in [
        ("literals", format!("fn f(x: i64) -> i64 {{\n    match x {{\n{arms}        _ => 0,\n    }}\n}}\nfn main() {{ print(f(5), \"\\n\"); }}\n"), true),
        ("tuples", format!("fn f(x: i64, b: u8) -> i64 {{\n    match (x, b) {{\n{tuples}        (5, 2) => 0,\n        _ => 0,\n    }}\n}}\nfn main() {{ print(f(5, 1), \"\\n\"); }}\n"), false),
    ] {
        let (r, s) = timed(text);
        match (r, ok) {
            (Ok(_), true) => {}
            (Err(e), false) => {
                assert_eq!(e.matches("error:").count(), 1, "{what}: {e}");
                assert!(e.contains("this pattern is never reached: the patterns above match every value it does"), "{what}: {e}");
            }
            (r, _) => panic!("{what}: {r:?}"),
        }
        // (The tuples' rows are still specialized for each arm: quadratic,
        // as the algorithm is, at some 0.5 s for 2,000.)
        assert!(s < limit(), "{what}: {s:.2} s");
    }
}
