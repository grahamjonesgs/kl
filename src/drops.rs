//! Automatic drop (milestone A, KL_LANGUAGE_PLAN.md §27): where each owner
//! is dropped, worked out on the typed tree before monomorphization.

use crate::hir::{ExprKind as H, Program};

/// Number every `return`, `break` and `continue` of each function (from
/// 1), so that a drop's plan can say which exit it is for (plan §27.8).
pub fn number_exits(prog: &mut Program) {
    for f in &mut prog.funcs {
        let mut n = 0;
        crate::mono::walk_block_mut(&mut f.body, &mut |e| {
            if let H::Return(_, id) | H::Break(_, _, id) | H::Continue(_, id) = &mut e.kind {
                n += 1;
                *id = n;
            }
        });
    }
}
