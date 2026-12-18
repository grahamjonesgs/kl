//! KF15 (SELF_HOSTING_PLAN §82): a program klc checked slowly, compiled to
//! IR within a time limit, in the manner of kf9_tests.rs.

use crate::target::{Mmio, Target};

/// `text` compiled to IR for x86_64-linux, on klc's own stack, with the
/// seconds it took; the diagnostics on an error.
fn timed(text: String) -> (Result<String, String>, f64) {
    crate::on_klc_stack(move || {
        let t = std::time::Instant::now();
        let r = crate::driver::compile_to_ll(std::path::Path::new("t.kl"), Some(&text), Target::X86_64Linux, Mmio::Mock, false, false, false, false).map(|c| c.ll);
        (r, t.elapsed().as_secs_f64())
    })
    .unwrap()
}

/// 8,000 generic functions bounded by a trait with an associated type
/// (the suite's `many_projections`), then 2,000 default methods of another
/// trait, each with its own `where Self.A: From<U>`: the KF14 review's
/// perf/mixA_inplace.kl. After each such method `local_param_copies`
/// gathered every parameter's projections by owner into a new map, so the
/// time grew as methods x parameters (32 s in release); the map is now kept
/// as the parameters grow (`Globals.proj_children`), about 1 s. klk had
/// the same shape (a scan of every parameter per method, 2.8 s) and keeps
/// the same index.
#[test]
fn many_methods_with_their_own_where_are_quick() {
    let mut src = String::from("trait G: Copy { type Up: G; fn up(self: Self) -> Self.Up; }\n#[derive(Copy)]\nstruct E {}\nimpl G for E { type Up = E; fn up(self: Self) -> E { self } }\n");
    for i in 0..8000 {
        src.push_str(&format!("fn f{i}<P: G>(c: P) -> i64 {{ f{}(c.up()) }}\n", (i + 1) % 8000));
    }
    src.push_str("struct C { d: i64 }\nimpl From<i64> for C { fn from(x: i64) -> C { C { d: x } } }\ntrait Tr { fn t(self) -> i64; }\nimpl Tr for i64 { fn t(self) -> i64 { *self } }\ntrait K {\n    type A;\n");
    for i in 0..2000 {
        src.push_str(&format!("    fn c{i}<U: Tr>(self, u: U) -> Self.A where Self.A: From<U> {{ u.t(); u.into() }}\n"));
    }
    src.push_str("}\nstruct W {}\nimpl K for W { type A = C; }\nfn main() { let w = W {}; print(w.c1999(8).d, \"\\n\"); }\n");
    let (r, s) = timed(src);
    assert!(r.is_ok(), "{r:?}");
    // (Generous: a loaded machine; a debug build is some ten times slower.)
    let limit = if cfg!(debug_assertions) { 100.0 } else { 10.0 };
    assert!(s < limit, "{s:.2} s");
}
