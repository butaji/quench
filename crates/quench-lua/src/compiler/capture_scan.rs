//! Lexical capture, closure creation, and goto pre-scan for a Lua 5.4 function body.

use super::ENV_NAME;
use crate::ast::{Block, Expr, FuncBody, LValue, Stmt, TableField};
use rustc_hash::FxHashSet;

pub(super) struct FnScan {
    pub(super) captured: FxHashSet<String>,
    pub(super) makes_closure: bool,
    pub(super) has_gotos: bool,
}

impl FnScan {
    pub(super) fn empty() -> Self {
        let mut captured = FxHashSet::default();
        captured.insert(ENV_NAME.to_owned());
        Self {
            captured,
            makes_closure: false,
            has_gotos: false,
        }
    }
}

pub(super) fn scan_block(block: &Block) -> FnScan {
    let mut scan = FnScan::empty();
    walk_stmts(&block.stmts, &mut scan, false);
    scan
}

fn walk_stmts(stmts: &[Stmt], scan: &mut FnScan, in_child: bool) {
    for stmt in stmts {
        walk_stmt(stmt, scan, in_child);
    }
}

fn walk_stmt(stmt: &Stmt, scan: &mut FnScan, in_child: bool) {
    match stmt {
        Stmt::Do { body } => walk_stmts(&body.stmts, scan, in_child),
        Stmt::Assign {
            targets, values, ..
        } => walk_assign(targets, values, scan, in_child),
        Stmt::Local { values, .. } | Stmt::Return { values, .. } => {
            walk_exprs(values, scan, in_child);
        }
        Stmt::LocalFunc { func, .. } => walk_child_fn(None, func, scan),
        Stmt::FuncDecl { path, func, .. } => {
            let root = in_child.then(|| path.first()).flatten();
            walk_child_fn(root, func, scan);
        }
        Stmt::Call(call) => walk_call(&call.callee, &call.args, scan, in_child),
        Stmt::Goto { .. } | Stmt::Label { .. } => {
            if !in_child {
                scan.has_gotos = true;
            }
        }
        Stmt::Break(_) => {}
        _ => walk_stmt_control(stmt, scan, in_child),
    }
}

fn walk_assign(targets: &[LValue], values: &[Expr], scan: &mut FnScan, in_child: bool) {
    for target in targets {
        walk_lvalue(target, scan, in_child);
    }
    walk_exprs(values, scan, in_child);
}

fn walk_stmt_control(stmt: &Stmt, scan: &mut FnScan, in_child: bool) {
    match stmt {
        Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, body) in branches {
                walk_expr(cond, scan, in_child);
                walk_stmts(&body.stmts, scan, in_child);
            }
            if let Some(blk) = else_block {
                walk_stmts(&blk.stmts, scan, in_child);
            }
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            walk_expr(cond, scan, in_child);
            walk_stmts(&body.stmts, scan, in_child);
        }
        Stmt::ForNum {
            start,
            stop,
            step,
            body,
            ..
        } => {
            walk_expr(start, scan, in_child);
            walk_expr(stop, scan, in_child);
            if let Some(s) = step {
                walk_expr(s, scan, in_child);
            }
            walk_stmts(&body.stmts, scan, in_child);
        }
        Stmt::ForIn { iters, body, .. } => {
            walk_exprs(iters, scan, in_child);
            walk_stmts(&body.stmts, scan, in_child);
        }
        _ => {}
    }
}

fn walk_lvalue(target: &LValue, scan: &mut FnScan, in_child: bool) {
    match target {
        LValue::Name { name, .. } => {
            if in_child {
                scan.captured.insert(name.clone());
            }
        }
        LValue::Field { table, .. } => walk_expr(table, scan, in_child),
        LValue::Index { table, key, .. } => {
            walk_expr(table, scan, in_child);
            walk_expr(key, scan, in_child);
        }
    }
}

fn walk_call(callee: &Expr, args: &[Expr], scan: &mut FnScan, in_child: bool) {
    walk_expr(callee, scan, in_child);
    walk_exprs(args, scan, in_child);
}

fn walk_exprs(exprs: &[Expr], scan: &mut FnScan, in_child: bool) {
    for expr in exprs {
        walk_expr(expr, scan, in_child);
    }
}

fn walk_expr(expr: &Expr, scan: &mut FnScan, in_child: bool) {
    match expr {
        Expr::Name(name, _) => {
            if in_child {
                scan.captured.insert(name.clone());
            }
        }
        Expr::Paren(inner, _)
        | Expr::Unary { expr: inner, .. }
        | Expr::Field { table: inner, .. } => {
            walk_expr(inner, scan, in_child);
        }
        Expr::Binary { left, right, .. }
        | Expr::Index {
            table: left,
            key: right,
            ..
        } => {
            walk_expr(left, scan, in_child);
            walk_expr(right, scan, in_child);
        }
        Expr::Call(call) => walk_call(&call.callee, &call.args, scan, in_child),
        Expr::Table { fields, .. } => walk_table_fields(fields, scan, in_child),
        Expr::Function(func) => walk_child_fn(None, func, scan),
        Expr::Nil(_)
        | Expr::Bool(..)
        | Expr::Int(..)
        | Expr::Float(..)
        | Expr::Str(..)
        | Expr::Vararg(_) => {}
    }
}

fn walk_table_fields(fields: &[TableField], scan: &mut FnScan, in_child: bool) {
    for field in fields {
        match field {
            TableField::Positional(e) | TableField::Named(_, e) => walk_expr(e, scan, in_child),
            TableField::Indexed(k, v) => {
                walk_expr(k, scan, in_child);
                walk_expr(v, scan, in_child);
            }
        }
    }
}

fn walk_child_fn(root: Option<&String>, func: &FuncBody, scan: &mut FnScan) {
    scan.makes_closure = true;
    if let Some(name) = root {
        scan.captured.insert(name.clone());
    }
    walk_stmts(&func.body.stmts, scan, true);
}
