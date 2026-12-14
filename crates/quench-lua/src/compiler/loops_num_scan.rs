//! Static recognition of integer literals in counted numeric `for` loops.

use super::expr::peel_parens;
use crate::ast::{Expr, UnOp};

pub(super) fn signed_int_literal(expr: &Expr) -> Option<i64> {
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
