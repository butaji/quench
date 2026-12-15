//! Recognition of integer literals, through parentheses and one negation.

use super::expr::peel_parens;
use crate::ast::{Expr, UnOp};

impl Expr {
    /// The value of an integer literal, negated once where written `-n` (through parentheses), else `None`.
    pub(super) fn as_const_int(&self) -> Option<i64> {
        match peel_parens(self) {
            Expr::Int(v, _) => Some(*v),
            Expr::Unary {
                op: UnOp::Neg,
                expr,
                ..
            } => match peel_parens(expr) {
                Expr::Int(v, _) => v.checked_neg(),
                Expr::Nil(..)
                | Expr::Bool(..)
                | Expr::Float(..)
                | Expr::Str(..)
                | Expr::Vararg(..)
                | Expr::Name(..)
                | Expr::Paren(..)
                | Expr::Unary { .. }
                | Expr::Binary { .. }
                | Expr::Table { .. }
                | Expr::Function(..)
                | Expr::Call(..)
                | Expr::Field { .. }
                | Expr::Index { .. } => None,
            },
            Expr::Nil(..)
            | Expr::Bool(..)
            | Expr::Float(..)
            | Expr::Str(..)
            | Expr::Vararg(..)
            | Expr::Name(..)
            | Expr::Paren(..)
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Table { .. }
            | Expr::Function(..)
            | Expr::Call(..)
            | Expr::Field { .. }
            | Expr::Index { .. } => None,
        }
    }
}
