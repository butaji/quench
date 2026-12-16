//! Which Lua names are assigned anywhere in a chunk. A local whose name is never assigned is a
//! plain DSL binding; any other local is a cell. Matching by name is conservative: a name
//! assigned in one scope makes every local of that name a cell.

use std::collections::HashSet;

use quench_lua_syntax::ast::{Block, CallExpr, Expr, FuncBody, LValue, Stmt, TableField};

pub fn assigned_names(block: &Block) -> HashSet<String> {
    let mut out = HashSet::new();
    block_names(block, &mut out);
    out
}

fn block_names(block: &Block, out: &mut HashSet<String>) {
    for stmt in &block.stmts {
        stmt_names(stmt, out);
    }
}

fn stmt_names(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::Do { body } => block_names(body, out),
        Stmt::Assign { targets, values, .. } => {
            for target in targets {
                target_names(target, out);
            }
            exprs_names(values, out);
        }
        Stmt::Local { values, .. } => exprs_names(values, out),
        Stmt::LocalFunc { func, .. } => block_names(&func.body, out),
        Stmt::FuncDecl { path, method, func } => {
            if let ([name], None) = (path.as_slice(), method) {
                out.insert(name.clone());
            }
            block_names(&func.body, out);
        }
        Stmt::Call(call) => call_names(call, out),
        Stmt::Break(_) | Stmt::Label { .. } | Stmt::Goto { .. } => {}
        control => control_names(control, out),
    }
}

fn control_names(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::If { branches, else_block } => {
            for (cond, body) in branches {
                expr_names(cond, out);
                block_names(body, out);
            }
            if let Some(body) = else_block {
                block_names(body, out);
            }
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            expr_names(cond, out);
            block_names(body, out);
        }
        Stmt::ForNum { start, stop, step, body, .. } => {
            expr_names(start, out);
            expr_names(stop, out);
            if let Some(step) = step {
                expr_names(step, out);
            }
            block_names(body, out);
        }
        Stmt::ForIn { iters, body, .. } => {
            exprs_names(iters, out);
            block_names(body, out);
        }
        Stmt::Return { values, .. } => exprs_names(values, out),
        _ => {}
    }
}

fn target_names(target: &LValue, out: &mut HashSet<String>) {
    match target {
        LValue::Name { name, .. } => {
            out.insert(name.clone());
        }
        LValue::Field { table, .. } => expr_names(table, out),
        LValue::Index { table, key, .. } => {
            expr_names(table, out);
            expr_names(key, out);
        }
    }
}

fn call_names(call: &CallExpr, out: &mut HashSet<String>) {
    expr_names(&call.callee, out);
    exprs_names(&call.args, out);
}

fn exprs_names(exprs: &[Expr], out: &mut HashSet<String>) {
    for expr in exprs {
        expr_names(expr, out);
    }
}

fn func_names(func: &FuncBody, out: &mut HashSet<String>) {
    block_names(&func.body, out);
}

fn expr_names(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Nil(_)
        | Expr::Bool(..)
        | Expr::Int(..)
        | Expr::Float(..)
        | Expr::Str(..)
        | Expr::Vararg(_)
        | Expr::Name(..) => {}
        Expr::Paren(inner, _) | Expr::Unary { expr: inner, .. } => expr_names(inner, out),
        Expr::Binary { left, right, .. } => {
            expr_names(left, out);
            expr_names(right, out);
        }
        Expr::Table { fields, .. } => {
            for field in fields {
                match field {
                    TableField::Positional(value) | TableField::Named(_, value) => expr_names(value, out),
                    TableField::Indexed(key, value) => {
                        expr_names(key, out);
                        expr_names(value, out);
                    }
                }
            }
        }
        Expr::Function(func) => func_names(func, out),
        Expr::Call(call) => call_names(call, out),
        Expr::Field { table, .. } => expr_names(table, out),
        Expr::Index { table, key, .. } => {
            expr_names(table, out);
            expr_names(key, out);
        }
    }
}
