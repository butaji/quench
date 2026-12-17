//! Name analysis for the lowering. A local is a plain DSL binding unless it must be a cell
//! (see `Lowerer::needs_cell`): it is assigned somewhere, and either a closure captures its
//! name or its function declares the name more than once. Matching by name is conservative:
//! a superset of the names is always safe.

use std::collections::{HashMap, HashSet};

use quench_lua_syntax::ast::{Block, CallExpr, Expr, FuncBody, LValue, Stmt, TableField};

/// One name event of a walk over the AST.
pub(crate) enum Ev<'a> {
    /// A name read.
    Ref(&'a str),
    /// A bare name assigned (`x = e`, or `function x() end`).
    Assign(&'a str),
    /// A name declared by `local`, a `for` header or a parameter.
    Decl(&'a str),
    /// A function value, when the walk does not enter it.
    Func(&'a FuncBody),
}

/// What a function body does with its own names: the names its nested closures mention, and
/// how many times the body (parameters included) declares each name.
#[derive(Default)]
pub(crate) struct Frame {
    pub captured: HashSet<String>,
    pub declared: HashMap<String, usize>,
}

/// Every name assigned anywhere in a chunk, nested functions included.
pub fn assigned_names(block: &Block) -> HashSet<String> {
    let mut out = Vec::new();
    block_events(block, true, &mut out);
    assigned_of(&out)
}

/// The names a statement assigns, not counting the bodies of the functions it contains.
pub(crate) fn assigned_in(stmt: &Stmt) -> HashSet<String> {
    let mut out = Vec::new();
    stmt_events(stmt, false, &mut out);
    assigned_of(&out)
}

/// The frame of a function with these parameters and body.
pub(crate) fn frame(params: &[String], body: &Block) -> Frame {
    let mut events = Vec::new();
    block_events(body, false, &mut events);
    let mut frame = Frame::default();
    for name in params {
        *frame.declared.entry(name.clone()).or_default() += 1;
    }
    for ev in &events {
        match ev {
            Ev::Decl(name) => *frame.declared.entry((*name).to_owned()).or_default() += 1,
            Ev::Func(func) => {
                let mut inner = Vec::new();
                func_events(func, &mut inner);
                frame.captured.extend(names_of(&inner));
            }
            Ev::Ref(_) | Ev::Assign(_) => {}
        }
    }
    frame
}

fn assigned_of(events: &[Ev]) -> HashSet<String> {
    events
        .iter()
        .filter_map(|ev| match ev {
            Ev::Assign(name) => Some((*name).to_owned()),
            _ => None,
        })
        .collect()
}

fn names_of(events: &[Ev]) -> Vec<String> {
    events
        .iter()
        .filter_map(|ev| match ev {
            Ev::Ref(name) | Ev::Assign(name) | Ev::Decl(name) => Some((*name).to_owned()),
            Ev::Func(_) => None,
        })
        .collect()
}

fn block_events<'a>(block: &'a Block, descend: bool, out: &mut Vec<Ev<'a>>) {
    for stmt in &block.stmts {
        stmt_events(stmt, descend, out);
    }
}

/// A function's parameters and body, with every nested function's names.
fn func_events<'a>(func: &'a FuncBody, out: &mut Vec<Ev<'a>>) {
    out.extend(func.params.iter().map(|p| Ev::Decl(p.as_str())));
    block_events(&func.body, true, out);
}

fn function_events<'a>(func: &'a FuncBody, descend: bool, out: &mut Vec<Ev<'a>>) {
    if descend {
        func_events(func, out);
    } else {
        out.push(Ev::Func(func));
    }
}

fn stmt_events<'a>(stmt: &'a Stmt, descend: bool, out: &mut Vec<Ev<'a>>) {
    match stmt {
        Stmt::Do { body } => block_events(body, descend, out),
        Stmt::Assign { targets, values, .. } => {
            for target in targets {
                lvalue_events(target, descend, out);
            }
            exprs_events(values, descend, out);
        }
        Stmt::Local { names, values, .. } => {
            out.extend(names.iter().map(|(name, _)| Ev::Decl(name.as_str())));
            exprs_events(values, descend, out);
        }
        Stmt::LocalFunc { name, func } => {
            out.push(Ev::Decl(name.as_str()));
            function_events(func, descend, out);
        }
        Stmt::FuncDecl { path, method, func } => {
            match (path.as_slice(), method.as_deref()) {
                ([name], None) => out.push(Ev::Assign(name.as_str())),
                ([first, ..], _) => out.push(Ev::Ref(first.as_str())),
                ([], _) => {}
            }
            function_events(func, descend, out);
        }
        Stmt::Call(call) => call_events(call, descend, out),
        other => control_events(other, descend, out),
    }
}

fn control_events<'a>(stmt: &'a Stmt, descend: bool, out: &mut Vec<Ev<'a>>) {
    match stmt {
        Stmt::If { branches, else_block } => {
            for (cond, body) in branches {
                expr_events(cond, descend, out);
                block_events(body, descend, out);
            }
            if let Some(body) = else_block {
                block_events(body, descend, out);
            }
        }
        Stmt::While { cond, body } | Stmt::Repeat { body, cond } => {
            expr_events(cond, descend, out);
            block_events(body, descend, out);
        }
        Stmt::ForNum { .. } | Stmt::ForIn { .. } => for_events(stmt, descend, out),
        Stmt::Return { values, .. } => exprs_events(values, descend, out),
        _ => {}
    }
}

/// The header and body of a numeric or generic `for`: its variables are declared.
fn for_events<'a>(stmt: &'a Stmt, descend: bool, out: &mut Vec<Ev<'a>>) {
    match stmt {
        Stmt::ForNum { var, start, stop, step, body, .. } => {
            out.push(Ev::Decl(var.as_str()));
            expr_events(start, descend, out);
            expr_events(stop, descend, out);
            if let Some(step) = step {
                expr_events(step, descend, out);
            }
            block_events(body, descend, out);
        }
        Stmt::ForIn { vars, iters, body, .. } => {
            out.extend(vars.iter().map(|v| Ev::Decl(v.as_str())));
            exprs_events(iters, descend, out);
            block_events(body, descend, out);
        }
        _ => {}
    }
}

fn lvalue_events<'a>(target: &'a LValue, descend: bool, out: &mut Vec<Ev<'a>>) {
    match target {
        LValue::Name { name, .. } => out.push(Ev::Assign(name.as_str())),
        LValue::Field { table, .. } => expr_events(table, descend, out),
        LValue::Index { table, key, .. } => {
            expr_events(table, descend, out);
            expr_events(key, descend, out);
        }
    }
}

fn call_events<'a>(call: &'a CallExpr, descend: bool, out: &mut Vec<Ev<'a>>) {
    expr_events(&call.callee, descend, out);
    exprs_events(&call.args, descend, out);
}

fn exprs_events<'a>(exprs: &'a [Expr], descend: bool, out: &mut Vec<Ev<'a>>) {
    for expr in exprs {
        expr_events(expr, descend, out);
    }
}

fn expr_events<'a>(expr: &'a Expr, descend: bool, out: &mut Vec<Ev<'a>>) {
    match expr {
        Expr::Name(name, _) => out.push(Ev::Ref(name.as_str())),
        Expr::Paren(inner, _) | Expr::Unary { expr: inner, .. } => expr_events(inner, descend, out),
        Expr::Binary { left, right, .. } => {
            expr_events(left, descend, out);
            expr_events(right, descend, out);
        }
        Expr::Table { fields, .. } => table_events(fields, descend, out),
        Expr::Function(func) => function_events(func, descend, out),
        Expr::Call(call) => call_events(call, descend, out),
        Expr::Field { table, .. } => expr_events(table, descend, out),
        Expr::Index { table, key, .. } => {
            expr_events(table, descend, out);
            expr_events(key, descend, out);
        }
        _ => {}
    }
}

fn table_events<'a>(fields: &'a [TableField], descend: bool, out: &mut Vec<Ev<'a>>) {
    for field in fields {
        match field {
            TableField::Positional(value) | TableField::Named(_, value) => expr_events(value, descend, out),
            TableField::Indexed(key, value) => {
                expr_events(key, descend, out);
                expr_events(value, descend, out);
            }
        }
    }
}
