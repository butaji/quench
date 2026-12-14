//! Static pre-checks for splitting Lua 5.4 counted numeric `for` loops.

use super::expr::peel_parens;
use crate::ast::{Expr, LValue, Stmt, TableField, UnOp};
use quench_runtime::vm::operations::binary_operator;

pub(super) const SAFE_FOR_LIMIT: i64 = 1_i64 << 29;
const MAX_FAST_CONST_STEP: u64 = 1_u64 << 28;
const _: () = assert!(SAFE_FOR_LIMIT as u64 + MAX_FAST_CONST_STEP <= i32::MAX as u64);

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

pub(super) fn safe_const_step(expr: &Expr) -> Option<i64> {
    let val = signed_int_literal(expr)?;
    (val != 0 && val.unsigned_abs() <= MAX_FAST_CONST_STEP).then_some(val)
}

pub(super) fn safe_bound(expr: &Expr) -> Option<i64> {
    signed_int_literal(expr).filter(|v| v.unsigned_abs() <= SAFE_FOR_LIMIT as u64)
}

pub(super) fn step_cmp_op(asc: bool) -> u32 {
    if asc {
        binary_operator::LessEqualThan
    } else {
        binary_operator::GreaterEqualThan
    }
}

pub(super) fn block_allows_split(stmts: &[Stmt]) -> bool {
    stmts.iter().all(stmt_allows_split)
}

fn stmt_allows_split(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::ForNum { .. }
        | Stmt::Label { .. }
        | Stmt::Goto { .. }
        | Stmt::LocalFunc { .. }
        | Stmt::FuncDecl { .. } => false,
        Stmt::Do { body } => block_allows_split(&body.stmts),
        Stmt::Assign {
            targets, values, ..
        } => targets.iter().all(lvalue_allows_split) && exprs_allow_split(values),
        Stmt::Local { values, .. } | Stmt::Return { values, .. } => exprs_allow_split(values),
        Stmt::Call(call) => call_allows_split(&call.callee, &call.args),
        Stmt::Break(_) => true,
        _ => control_stmt_allows_split(stmt),
    }
}

fn control_stmt_allows_split(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::If {
            branches,
            else_block,
        } => {
            branches
                .iter()
                .all(|(c, b)| expr_allows_split(c) && block_allows_split(&b.stmts))
                && else_block
                    .as_ref()
                    .is_none_or(|b| block_allows_split(&b.stmts))
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            expr_allows_split(cond) && block_allows_split(&body.stmts)
        }
        Stmt::ForIn { iters, body, .. } => {
            exprs_allow_split(iters) && block_allows_split(&body.stmts)
        }
        _ => false,
    }
}

fn lvalue_allows_split(target: &LValue) -> bool {
    match target {
        LValue::Name { .. } => true,
        LValue::Field { table, .. } => expr_allows_split(table),
        LValue::Index { table, key, .. } => expr_allows_split(table) && expr_allows_split(key),
    }
}

fn call_allows_split(callee: &Expr, args: &[Expr]) -> bool {
    expr_allows_split(callee) && exprs_allow_split(args)
}

fn exprs_allow_split(exprs: &[Expr]) -> bool {
    exprs.iter().all(expr_allows_split)
}

fn expr_allows_split(expr: &Expr) -> bool {
    match expr {
        Expr::Function(_) => false,
        Expr::Paren(e, _) | Expr::Unary { expr: e, .. } | Expr::Field { table: e, .. } => {
            expr_allows_split(e)
        }
        Expr::Binary { left, right, .. }
        | Expr::Index {
            table: left,
            key: right,
            ..
        } => expr_allows_split(left) && expr_allows_split(right),
        Expr::Call(call) => call_allows_split(&call.callee, &call.args),
        Expr::Table { fields, .. } => fields.iter().all(field_allows_split),
        _ => true,
    }
}

fn field_allows_split(field: &TableField) -> bool {
    match field {
        TableField::Positional(e) | TableField::Named(_, e) => expr_allows_split(e),
        TableField::Indexed(k, v) => expr_allows_split(k) && expr_allows_split(v),
    }
}
