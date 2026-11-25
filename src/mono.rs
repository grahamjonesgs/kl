//! Monomorphization (milestone U, plan §23.6): the one walk that decides
//! which functions a build reaches. From U4 on it also makes the instances
//! of generic functions and types; lower.rs lowers what it reached
//! (`Program::reached`), so a function can't be lowered without being
//! reached, nor reached for nothing (D26).

use crate::hir::{self, ExprKind as H, Program};

/// Which functions to lower: every function, handler and C declaration,
/// and the methods and associated functions (milestone R, keyed with
/// `::`) that they refer to, directly or through other methods, or that
/// a top-level variable's value does. A library's methods a program
/// doesn't use cost nothing, and the IR of a program that uses no
/// methods is what it was before methods existed. The same for klc's
/// libraries' functions that take or return an f64 (milestone N,
/// `Program::lazy`): only when reached. With `test`, the test program of
/// `klc test` (milestone P), whose tests are reached too.
pub fn reached(prog: &Program, test: bool) -> Vec<bool> {
    let mut keep: Vec<bool> = prog.funcs.iter().enumerate().map(|(i, f)| !f.name.contains("::") && !prog.lazy.get(i).copied().unwrap_or(false)).collect();
    // The tests (milestone P) only in the test program (`klc test`).
    for t in &prog.tests {
        keep[t.func] = test && !t.library;
        keep[t.run] = test && !t.library;
    }
    let mut todo: Vec<usize> = (0..prog.funcs.len()).filter(|&i| keep[i]).collect();
    let mut found: Vec<usize> = Vec::new();
    for gl in &prog.globals {
        crate::own::walk_expr(&gl.init, &mut |e| called(e, &mut found), &mut |_| {});
    }
    loop {
        for f in found.drain(..) {
            if !keep[f] {
                keep[f] = true;
                todo.push(f);
            }
        }
        let Some(id) = todo.pop() else { break };
        crate::own::walk_block(&prog.funcs[id].body, &mut |e| called(e, &mut found), &mut |_| {});
    }
    keep
}

/// The function `e` calls or refers to, if any.
fn called(e: &hir::Expr, out: &mut Vec<usize>) {
    if let H::Call(f, _, _) | H::FuncRef(f, _) = &e.kind {
        out.push(*f);
    }
}
