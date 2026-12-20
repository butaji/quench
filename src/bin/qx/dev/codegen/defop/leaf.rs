//! Block helpers the native printer shares: the operands of a call, the temporaries a Block binds,
//! and their names and paths.

use super::Program;
use ql::block::Ref;
use crate::dev::codegen::emit::R;
use crate::dev::codegen::tokens::{T, t};

/// Lower a call's operands in order, keeping each operand's setup beside its expression.
pub(super) fn operands(args: &[Ref], mut operand: impl FnMut(Ref) -> R<(T, T)>) -> R<(T, Vec<T>)> {
    let (mut pre, mut exprs) = (t(), Vec::new());
    for &arg in args {
        let (setup, expr) = operand(arg)?;
        pre = pre.add(setup);
        exprs.push(expr);
    }
    Ok((pre, exprs))
}

/// The temporaries `(t N)` a handler's own body binds (not its `rt` handlers').
pub fn temps(p: &Program, b: Ref, out: &mut std::collections::BTreeSet<i64>) {
    let Some(items) = p.b.list(b) else { return };
    match p.b.form(b) {
        Some(("t", &[n])) => _ = p.int(n).map(|n| out.insert(n)),
        Some(("rt", _)) => {}
        _ => items.iter().for_each(|&i| temps(p, i, out)),
    }
}

pub fn temp(n: i64) -> String {
    format!("t_{n}")
}

pub fn path(p: &str) -> T {
    t().path(&p.split("::").collect::<Vec<_>>())
}

