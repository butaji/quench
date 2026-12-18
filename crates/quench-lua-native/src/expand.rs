//! Compile-time expansion of literal `load("...")` chunks and immediate thunk folding.

use quench_lua::ast::{Block, CallExpr, Expr, FuncBody, LValue, Stmt, TableField};
use quench_lua::parser::parse_chunk;

/// Expands literal `load("...")` chunks into AST closures across `block`.
pub fn expand_literal_loads(block: &mut Block) {
    for stmt in &mut block.stmts {
        expand_stmt(stmt);
    }
}

fn expand_stmt(stmt: &mut Stmt) {
    match stmt {
        Stmt::Do { body } => expand_literal_loads(body),
        Stmt::Assign { targets, values, .. } => {
            targets.iter_mut().for_each(expand_lvalue);
            values.iter_mut().for_each(expand_expr);
        }
        Stmt::Local { values, .. } => values.iter_mut().for_each(expand_expr),
        Stmt::LocalFunc { func, .. } | Stmt::FuncDecl { func, .. } => {
            expand_literal_loads(&mut func.body);
        }
        Stmt::Call(call) => {
            expand_expr(&mut call.callee);
            call.args.iter_mut().for_each(expand_expr);
        }
        Stmt::Return { values, .. } => values.iter_mut().for_each(expand_expr),
        _ => expand_stmt_control(stmt),
    }
}

fn expand_stmt_control(stmt: &mut Stmt) {
    match stmt {
        Stmt::If { branches, else_block } => {
            for (cond, body) in branches {
                expand_expr(cond);
                expand_literal_loads(body);
            }
            if let Some(body) = else_block {
                expand_literal_loads(body);
            }
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            expand_expr(cond);
            expand_literal_loads(body);
        }
        Stmt::ForNum { start, stop, step, body, .. } => {
            expand_expr(start);
            expand_expr(stop);
            if let Some(step) = step {
                expand_expr(step);
            }
            expand_literal_loads(body);
        }
        Stmt::ForIn { iters, body, .. } => {
            iters.iter_mut().for_each(expand_expr);
            expand_literal_loads(body);
        }
        Stmt::Do { .. }
        | Stmt::Assign { .. }
        | Stmt::Local { .. }
        | Stmt::LocalFunc { .. }
        | Stmt::FuncDecl { .. }
        | Stmt::Call(_)
        | Stmt::Return { .. }
        | Stmt::Break(_)
        | Stmt::Label { .. }
        | Stmt::Goto { .. } => {}
    }
}

fn expand_lvalue(lv: &mut LValue) {
    match lv {
        LValue::Name { .. } => {}
        LValue::Field { table, .. } => expand_expr(table),
        LValue::Index { table, key, .. } => {
            expand_expr(table);
            expand_expr(key);
        }
    }
}

fn expand_expr(expr: &mut Expr) {
    match expr {
        Expr::Paren(inner, _) | Expr::Unary { expr: inner, .. } => expand_expr(inner),
        Expr::Binary { left, right, .. } => {
            expand_expr(left);
            expand_expr(right);
        }
        Expr::Table { fields, .. } => fields.iter_mut().for_each(expand_field),
        Expr::Function(func) => expand_literal_loads(&mut func.body),
        Expr::Field { table, .. } => expand_expr(table),
        Expr::Index { table, key, .. } => {
            expand_expr(table);
            expand_expr(key);
        }
        Expr::Call(_) => expand_call_node(expr),
        Expr::Nil(_) | Expr::Bool(..) | Expr::Int(..) | Expr::Float(..) | Expr::Str(..) | Expr::Vararg(_) | Expr::Name(..) => {}
    }
}

fn expand_field(field: &mut TableField) {
    match field {
        TableField::Positional(e) | TableField::Named(_, e) => expand_expr(e),
        TableField::Indexed(k, v) => {
            expand_expr(k);
            expand_expr(v);
        }
    }
}

fn expand_call_node(expr: &mut Expr) {
    let Expr::Call(call) = expr else {
        return;
    };
    expand_expr(&mut call.callee);
    call.args.iter_mut().for_each(expand_expr);
    let folded_load = try_fold_load_call(call, call.span);
    if let Some(rep) = folded_load {
        *expr = rep;
        return;
    }
    if let Expr::Call(call) = expr
        && let Some(rep) = try_fold_assert_or_thunk(call)
    {
        *expr = rep;
    }
}

fn try_fold_load_call(call: &CallExpr, span: quench_lua::ast::Span) -> Option<Expr> {
    if call.method.is_some() || call.args.len() != 1 {
        return None;
    }
    let Expr::Name(name, _) = &*call.callee else {
        return None;
    };
    if name != "load" {
        return None;
    }
    let Expr::Str(bytes, _) = &call.args[0] else {
        return None;
    };
    let mut body = parse_chunk(bytes).ok()?;
    expand_literal_loads(&mut body);
    Some(Expr::Function(FuncBody { params: Vec::new(), variadic: false, body, span }))
}

fn try_fold_assert_or_thunk(call: &mut CallExpr) -> Option<Expr> {
    if call.method.is_some() {
        return None;
    }
    if let Expr::Name(name, _) = &*call.callee
        && name == "assert"
        && call.args.len() == 1
        && matches!(call.args[0], Expr::Function(_))
    {
        return Some(call.args.swap_remove(0));
    }
    if call.args.is_empty()
        && let Expr::Function(fb) = &mut *call.callee
        && fb.params.is_empty()
        && let [Stmt::Return { values, .. }] = fb.body.stmts.as_mut_slice()
        && values.len() == 1
        && !values[0].is_multival()
    {
        return Some(values.swap_remove(0));
    }
    None
}
