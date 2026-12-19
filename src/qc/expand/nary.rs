//! The variadic arithmetic forms as the binary ops they fold to, left to right: `(+ a b c)` is
//! `(+ (+ a b) c)`. No operand is the identity (`0` for `+`, `1` for `*`), one operand is itself.

use crate::block::{Blocks, Ref};

/// Each variadic operator and its identity: its value on no operands.
const FOLDS: &[(&str, i64)] = &[("+", 0), ("*", 1)];

/// `e` with each variadic arithmetic form in it folded to binary ones. Quoted data is left as it is.
pub fn lower(b: &mut Blocks, e: Ref) -> Ref {
    let Some(items) = b.list(e).map(<[Ref]>::to_vec) else { return e };
    if b.quoted(e).is_some() {
        return e;
    }
    let out: Vec<Ref> = items.iter().map(|&i| lower(b, i)).collect();
    let op = out.first().and_then(|&h| b.sym(h)).and_then(|n| FOLDS.iter().find(|(o, _)| *o == n)).map(|&(_, id)| id);
    match (op, out.as_slice()) {
        (Some(id), [_]) => b.int(id),
        (Some(_), [_, only]) => *only,
        (Some(_), [head, first, rest @ ..]) => {
            let head = *head;
            rest.iter().fold(*first, |acc, &x| b.node_of(&[head, acc, x]))
        }
        _ => if out == items { e } else { b.node_of(&out) },
    }
}
