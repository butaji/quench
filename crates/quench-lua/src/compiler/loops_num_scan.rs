//! Recognition of integer literals, through parentheses and one negation.

use super::expr::peel_parens;
use crate::ast::{Expr, UnOp};

/// The value of an integer literal, negated once where written `-n` (through parentheses), else `None`.
pub(super) fn as_const_int(expr: &Expr) -> Option<i64> {
    match peel_parens(expr) {
        Expr::Int(v, _) => Some(*v),
        Expr::Unary {
            op: UnOp::Neg,
            expr,
            ..
        } => match peel_parens(expr) {
            Expr::Int(v, _) => v.checked_neg(),
            _ => None,
        },
        _ => None,
    }
}
