//! Static HIR call scanner for Cranelift frames.

use crate::hir::*;

pub(super) fn block_has_calls(block: &IrBlock) -> bool {
    block.stmts.iter().any(stmt_has_calls)
}

fn stmt_has_calls(stmt: &IrStmt) -> bool {
    match stmt {
        IrStmt::Do(b) => block_has_calls(b),
        IrStmt::Call(_) | IrStmt::ForIn { .. } => true,
        IrStmt::Assign { targets, values } => {
            targets.iter().any(lvalue_has_calls) || values.iter().any(expr_has_calls)
        }
        IrStmt::Local { values, .. } | IrStmt::Return(values) => values.iter().any(expr_has_calls),
        IrStmt::If { branches, else_block } => {
            branches.iter().any(|(c, b)| expr_has_calls(c) || block_has_calls(b))
                || else_block.as_ref().is_some_and(block_has_calls)
        }
        IrStmt::While { cond, body } | IrStmt::Repeat { body, cond } => {
            expr_has_calls(cond) || block_has_calls(body)
        }
        IrStmt::ForNum { start, stop, step, body, .. } => {
            expr_has_calls(start)
                || expr_has_calls(stop)
                || step.as_ref().is_some_and(expr_has_calls)
                || block_has_calls(body)
        }
        IrStmt::Break => false,
    }
}

fn lvalue_has_calls(lv: &IrLValue) -> bool {
    match lv {
        IrLValue::Field { table, .. } => expr_has_calls(table),
        IrLValue::Index { table, key } => expr_has_calls(table) || expr_has_calls(key),
        _ => false,
    }
}

fn expr_has_calls(e: &IrExpr) -> bool {
    match e {
        IrExpr::Call(_) => true,
        IrExpr::Unary { expr, .. } | IrExpr::Field { table: expr, .. } => expr_has_calls(expr),
        IrExpr::Binary { left, right, .. } | IrExpr::Index { table: left, key: right } => {
            expr_has_calls(left) || expr_has_calls(right)
        }
        IrExpr::Table { fields, .. } => fields.iter().any(|f| match f {
            IrTableField::Positional(v) | IrTableField::Named(_, v) => expr_has_calls(v),
            IrTableField::Indexed(k, v) => expr_has_calls(k) || expr_has_calls(v),
        }),
        _ => false,
    }
}
