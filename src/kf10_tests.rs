//! KF10 (SELF_HOSTING_PLAN §69): klc bugs SH5 and SH6 found. The
//! references fix's test is lsp_tests.rs `kf10_references_are_rename_edits`.

use crate::target::{Mmio, Target};

/// `text`'s diagnostics (it must be refused).
fn refused(text: &str) -> String {
    let text = text.to_string();
    crate::on_klc_stack(move || crate::driver::compile_to_ll(std::path::Path::new("t.kl"), Some(&text), Target::X86_64Linux, Mmio::Mock, false, false, false, false).map(|c| c.ll))
        .unwrap()
        .expect_err("refused")
}

/// z50: the "give them" help of a trait method's call names the method's
/// own type parameters, with a method call nested in its arguments (it
/// cleared `method_own`, so `Iterator.map` was said to take `<Self, B, F>`);
/// and a plain generic call nested in a trait method's arguments names all
/// of its own (it saw the outer call's `method_own`: `gb` "took `<>`").
#[test]
fn z50_give_them_help() {
    let bag = "struct Bag { n: i64 }\nimpl FromIterator<i64> for Bag { fn from_iter<I: Iterator<Item = i64>>(it: I) -> Bag { var n = 0; for x in it { n += x; } Bag { n: n } } }\nfn gb<B: FromIterator<i64>>() -> B { (0..3).collect() }\n";
    let e = refused(&format!("{bag}fn main() {{\n    let r: [dyn][dyn]i64 = (0..3).map(|x| (0..x).rev().collect()).collect(); print(r);\n}}\n"));
    assert!(e.contains("give them: `.<TYPE, TYPE>` after the name (the method `Iterator.map` takes `<B, F>`)"), "{e}");
    let e = refused("fn main() {\n    let r = (0..3).map(|x| (0..x).map(|y| y).collect()).collect(); print(r);\n}\n");
    assert!(e.contains("the method `Iterator.map` takes `<B, F>`"), "{e}");
    let e = refused(&format!("{bag}fn main() {{\n    let c = (0..3).map(|x| gb()).count(); print(c);\n}}\n"));
    assert!(e.contains("the method `Iterator.map` takes `<B, F>`"), "{e}");
    assert!(e.contains("give them: `.<TYPE>` after the name (`gb` takes `<B>`)"), "{e}");
    let e = refused("fn pick<A, B>(a: A) -> A { a }\nfn main() {\n    let c = (0..3).map(|x| pick(x)).count(); print(c);\n}\n");
    assert!(e.contains("(`pick` takes `<A, B>`)"), "{e}");
    assert!(!e.contains("<Self"), "{e}");
}

/// KF11: `run_limited` converts its limit before the process starts, and a
/// limit past a `Duration`'s is no limit (it panicked after the spawn,
/// leaving the process running; the command line now refuses one).
#[test]
fn run_limited_takes_any_limit() {
    for limit in [1e305, f64::INFINITY, f64::NAN, 0.0, -1.0] {
        let r = crate::testrun::run_limited(&mut std::process::Command::new("true"), limit);
        let (_, _, status) = r.unwrap();
        // (A tiny limit may end before `true` does.)
        assert!(limit < 0.01 || limit.is_nan() || status.is_some_and(|s| s.success()), "{limit}");
    }
}
