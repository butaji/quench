//! The variadic arithmetic forms as the binary ops they fold to, left to right: `(+ a b c)` is
//! `(+ (+ a b) c)`. No operand is the identity (`0` for `+`, `1` for `*`), one operand is itself.

use crate::block::{Blocks, Ref};

/// Each variadic operator and its identity: its value on no operands.
const FOLDS: &[(&str, i64)] = &[("+", 0), ("*", 1)];

/// Whether form `out` is headed by a variadic operator.
pub fn folds(b: &Blocks, out: &[Ref]) -> bool {
    out.first().and_then(|&h| b.sym(h)).is_some_and(|n| FOLDS.iter().any(|(o, _)| *o == n))
}

/// The fold of form `out` (its parts already lowered) when its head is a variadic operator.
pub fn fold(b: &mut Blocks, out: &[Ref]) -> Option<Ref> {
    let id = out.first().and_then(|&h| b.sym(h)).and_then(|n| FOLDS.iter().find(|(o, _)| *o == n))?.1;
    Some(match out {
        [_] => b.int(id),
        [_, only] => *only,
        [head, first, rest @ ..] => {
            let head = *head;
            rest.iter().fold(*first, |acc, &x| b.node_of(&[head, acc, x]))
        }
        [] => return None,
    })
}
