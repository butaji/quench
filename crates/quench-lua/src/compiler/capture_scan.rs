//! Lexical capture, closure creation, and goto pre-scan for a Lua 5.4 function body.

use super::ENV_NAME;
use crate::ast::{Block, Expr, FuncBody, LValue, Stmt, TableField};
use rustc_hash::FxHashSet;

pub(super) struct FnScan {
    pub(super) captured: FxHashSet<String>,
    pub(super) makes_closure: bool,
    pub(super) has_gotos: bool,
    /// Whether the function's own body (not a nested function's) reads `...`: a chunk takes its
    /// arguments as a rest parameter only then.
    pub(super) reads_varargs: bool,
    /// The names bound inside the nested functions being walked, innermost last: a nested
    /// function's reference to one of them is its own local, not a capture of this function's.
    bound: Vec<String>,
}

impl FnScan {
    pub(super) fn empty() -> Self {
        let mut captured = FxHashSet::default();
        captured.insert(ENV_NAME.to_owned());
        Self {
            captured,
            makes_closure: false,
            has_gotos: false,
            reads_varargs: false,
            bound: Vec::new(),
        }
    }

    /// Notes a nested function's reference to `name`: a capture unless the nested functions
    /// bind it themselves.
    fn reference(&mut self, name: &str, in_child: bool) {
        if in_child && !self.bound.iter().any(|bound| bound == name) {
            self.captured.insert(name.to_owned());
        }
    }

    /// Binds `names` in the nested function's current scope (the walk tracks no bindings of
    /// this function's own: none of them can shadow a capture).
    fn bind<'a>(&mut self, names: impl IntoIterator<Item = &'a String>, in_child: bool) {
        if in_child {
            self.bound.extend(names.into_iter().cloned());
        }
    }
}

/// Walks `walk` in a block scope: the bindings it makes end with it.
fn scoped(scan: &mut FnScan, walk: impl FnOnce(&mut FnScan)) {
    let mark = scan.bound.len();
    walk(scan);
    scan.bound.truncate(mark);
}

fn walk_block(block: &Block, scan: &mut FnScan, in_child: bool) {
    scoped(scan, |scan| walk_stmts(&block.stmts, scan, in_child));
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
        Stmt::Do { body } => walk_block(body, scan, in_child),
        Stmt::Assign {
            targets, values, ..
        } => walk_assign(targets, values, scan, in_child),
        Stmt::Local { names, values, .. } => {
            walk_exprs(values, scan, in_child);
            scan.bind(names.iter().map(|(name, _)| name), in_child);
        }
        Stmt::Return { values, .. } => walk_exprs(values, scan, in_child),
        Stmt::Call(call) => walk_call(&call.callee, &call.args, scan, in_child),
        _ => walk_stmt_declaration(stmt, scan, in_child),
    }
}

/// A function declaration, a jump target or a jump; else a control statement.
fn walk_stmt_declaration(stmt: &Stmt, scan: &mut FnScan, in_child: bool) {
    match stmt {
        Stmt::LocalFunc { name, func } => {
            scan.bind([name], in_child);
            walk_child_fn(func, None, scan);
        }
        Stmt::FuncDecl { path, method, func } => {
            if let Some(root) = path.first() {
                scan.reference(root, in_child);
            }
            walk_child_fn(func, method.as_ref(), scan);
        }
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
                walk_block(body, scan, in_child);
            }
            if let Some(blk) = else_block {
                walk_block(blk, scan, in_child);
            }
        }
        Stmt::While { cond, body } => {
            walk_expr(cond, scan, in_child);
            walk_block(body, scan, in_child);
        }
        // The condition sees the body's locals.
        Stmt::Repeat { body, cond } => scoped(scan, |scan| {
            walk_stmts(&body.stmts, scan, in_child);
            walk_expr(cond, scan, in_child);
        }),
        Stmt::ForNum { .. } | Stmt::ForIn { .. } => walk_for(stmt, scan, in_child),
        _ => {}
    }
}

/// A numeric or generic `for`: its control expressions, then its body with its variables bound.
fn walk_for(stmt: &Stmt, scan: &mut FnScan, in_child: bool) {
    match stmt {
        Stmt::ForNum {
            var,
            start,
            stop,
            step,
            body,
            ..
        } => {
            walk_exprs([start, stop].into_iter().chain(step), scan, in_child);
            walk_loop_body([var], body, scan, in_child);
        }
        Stmt::ForIn {
            vars, iters, body, ..
        } => {
            walk_exprs(iters, scan, in_child);
            walk_loop_body(vars, body, scan, in_child);
        }
        _ => {}
    }
}

/// A loop's body, in whose scope its control variables are bound.
fn walk_loop_body<'a>(
    vars: impl IntoIterator<Item = &'a String>,
    body: &Block,
    scan: &mut FnScan,
    in_child: bool,
) {
    scoped(scan, |scan| {
        scan.bind(vars, in_child);
        walk_stmts(&body.stmts, scan, in_child);
    });
}

fn walk_lvalue(target: &LValue, scan: &mut FnScan, in_child: bool) {
    match target {
        LValue::Name { name, .. } => scan.reference(name, in_child),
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

fn walk_exprs<'a>(exprs: impl IntoIterator<Item = &'a Expr>, scan: &mut FnScan, in_child: bool) {
    for expr in exprs {
        walk_expr(expr, scan, in_child);
    }
}

fn walk_expr(expr: &Expr, scan: &mut FnScan, in_child: bool) {
    match expr {
        Expr::Name(name, _) => scan.reference(name, in_child),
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
        Expr::Function(func) => walk_child_fn(func, None, scan),
        Expr::Nil(_)
        | Expr::Bool(..)
        | Expr::Int(..)
        | Expr::Float(..)
        | Expr::Str(..) => {}
        Expr::Vararg(_) => scan.reads_varargs |= !in_child,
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

/// A nested function, whose parameters (and a method's `self`) it binds itself.
fn walk_child_fn(func: &FuncBody, method: Option<&String>, scan: &mut FnScan) {
    const SELF: &str = "self";
    scan.makes_closure = true;
    let receiver = method.map(|_| SELF.to_owned());
    walk_loop_body(func.params.iter().chain(&receiver), &func.body, scan, true);
}
