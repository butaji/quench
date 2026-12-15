//! Static recognition of integer literals in counted numeric `for` loops.

use super::expr::peel_parens;
use crate::ast::{Expr, UnOp};

/// The largest magnitude of a loop bound the front end proves static: its counter, limit and count stay well inside
/// the `i32` range the staged row boxes exactly.
pub(super) const SAFE_FOR_LIMIT: i64 = 1_i64 << 29;
/// The largest magnitude of a constant step the front end proves static.
const MAX_FAST_CONST_STEP: u64 = 1_u64 << 28;
const _: () = assert!(SAFE_FOR_LIMIT as u64 + MAX_FAST_CONST_STEP <= i32::MAX as u64);

/// Whether a loop's start, limit and step are integer literals the front end proves static (`safe_bound`,
/// `safe_const_step`): the window's Prep then skips its operand check (`CountedLoopPrep`'s flag).
pub(super) fn static_range(start: &Expr, stop: &Expr, step: Option<&Expr>) -> bool {
    safe_bound(start).is_some()
        && safe_bound(stop).is_some()
        && step.is_none_or(|step| safe_const_step(step).is_some())
}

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

pub(super) fn safe_const_step(expr: &Expr) -> Option<i64> {
    let val = expr.as_const_int()?;
    (val != 0 && val.unsigned_abs() <= MAX_FAST_CONST_STEP).then_some(val)
}

pub(super) fn safe_bound(expr: &Expr) -> Option<i64> {
    expr.as_const_int()
        .filter(|v| v.unsigned_abs() <= SAFE_FOR_LIMIT as u64)
}
