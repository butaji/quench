//! Static pre-checks for splitting Lua 5.4 counted numeric `for` loops.

use super::expr::peel_parens;
use crate::ast::{BinOp, Expr, LValue, Stmt, TableField, UnOp};
use quench_runtime::vm::operations::binary_operator;

pub(super) const SAFE_FOR_LIMIT: i64 = 1_i64 << 29;
pub(super) const MAX_SPLIT_FOR_DEPTH: u32 = 3;
const MAX_FAST_CONST_STEP: u64 = 1_u64 << 28;
const MAX_SPLIT_BODY_STMTS: usize = 64;
const MAX_SAFE_INT_OFFSET: i64 = 1024;

fn signed_int_literal(expr: &Expr) -> Option<i64> {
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

pub(super) fn is_safe_int_literal(expr: &Expr) -> bool {
    signed_int_literal(expr).is_some_and(|v| v.unsigned_abs() <= SAFE_FOR_LIMIT as u64)
}

pub(super) fn step_cmp_op(asc: bool) -> u32 {
    if asc {
        binary_operator::LessEqualThan
    } else {
        binary_operator::GreaterEqualThan
    }
}

pub(super) fn safe_int_start(
    expr: &Expr,
    step_val: i64,
    is_safe_var: impl Fn(&str) -> bool,
) -> bool {
    if is_safe_int_literal(expr) || safe_var_name(expr, &is_safe_var).is_some() {
        return true;
    }
    var_plus_offset(expr, &is_safe_var).is_some_and(|offset| {
        offset.abs() <= MAX_SAFE_INT_OFFSET
            && ((step_val > 0 && offset >= 0) || (step_val < 0 && offset <= 0))
    })
}

fn safe_var_name<'a>(expr: &'a Expr, is_safe_var: &impl Fn(&str) -> bool) -> Option<&'a str> {
    match peel_parens(expr) {
        Expr::Name(name, _) if is_safe_var(name) => Some(name.as_str()),
        _ => None,
    }
}

fn var_plus_offset(expr: &Expr, is_safe_var: &impl Fn(&str) -> bool) -> Option<i64> {
    let Expr::Binary {
        op, left, right, ..
    } = peel_parens(expr)
    else {
        return None;
    };
    if *op == BinOp::Add {
        if safe_var_name(left, is_safe_var).is_some() {
            return signed_int_literal(right);
        }
        if safe_var_name(right, is_safe_var).is_some() {
            return signed_int_literal(left);
        }
    } else if *op == BinOp::Sub && safe_var_name(left, is_safe_var).is_some() {
        return signed_int_literal(right).and_then(i64::checked_neg);
    }
    None
}

pub(super) fn block_allows_split(stmts: &[Stmt]) -> bool {
    block_stmt_count(stmts) <= MAX_SPLIT_BODY_STMTS && stmts.iter().all(stmt_allows_split)
}

fn block_stmt_count(stmts: &[Stmt]) -> usize {
    stmts.iter().map(stmt_nested_count).sum()
}

fn stmt_nested_count(stmt: &Stmt) -> usize {
    1 + match stmt {
        Stmt::Do { body }
        | Stmt::While { body, .. }
        | Stmt::Repeat { body, .. }
        | Stmt::ForNum { body, .. }
        | Stmt::ForIn { body, .. } => block_stmt_count(&body.stmts),
        Stmt::If {
            branches,
            else_block,
        } => {
            branches
                .iter()
                .map(|(_, b)| block_stmt_count(&b.stmts))
                .sum::<usize>()
                + else_block
                    .as_ref()
                    .map_or(0, |b| block_stmt_count(&b.stmts))
        }
        _ => 0,
    }
}

fn stmt_allows_split(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Label { .. }
        | Stmt::Goto { .. }
        | Stmt::LocalFunc { .. }
        | Stmt::FuncDecl { .. } => false,
        Stmt::Do { body } => stmts_allow_split(&body.stmts),
        Stmt::Assign {
            targets, values, ..
        } => targets.iter().all(lvalue_allows_split) && exprs_allow_split(values),
        Stmt::Local { values, .. } | Stmt::Return { values, .. } => exprs_allow_split(values),
        Stmt::Call(call) => call_allows_split(&call.callee, &call.args),
        Stmt::Break(_) => true,
        _ => control_stmt_allows_split(stmt),
    }
}

fn stmts_allow_split(stmts: &[Stmt]) -> bool {
    stmts.iter().all(stmt_allows_split)
}

fn control_stmt_allows_split(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::If {
            branches,
            else_block,
        } => {
            branches
                .iter()
                .all(|(c, b)| expr_allows_split(c) && stmts_allow_split(&b.stmts))
                && else_block
                    .as_ref()
                    .is_none_or(|b| stmts_allow_split(&b.stmts))
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            expr_allows_split(cond) && stmts_allow_split(&body.stmts)
        }
        Stmt::ForNum { .. } => for_num_allows_split(stmt),
        Stmt::ForIn { iters, body, .. } => {
            exprs_allow_split(iters) && stmts_allow_split(&body.stmts)
        }
        _ => false,
    }
}

fn for_num_allows_split(stmt: &Stmt) -> bool {
    let Stmt::ForNum {
        start,
        stop,
        step,
        body,
        ..
    } = stmt
    else {
        return false;
    };
    expr_allows_split(start)
        && expr_allows_split(stop)
        && step.as_ref().is_none_or(expr_allows_split)
        && stmts_allow_split(&body.stmts)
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
