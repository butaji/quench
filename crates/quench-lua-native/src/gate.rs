//! Cost and closed-world semantic gate for native Lua compilation.

use quench_lua::ast::{Block, Expr, LValue, LocalAttr, Stmt, TableField, UnOp};

use crate::abi::{I48_MAX, I48_MIN};

const MIN_FUNCTIONS_WITHOUT_LOOP: usize = 2;

const REJECTED_GLOBALS: &[&str] = &[
    "load",
    "loadstring",
    "dofile",
    "loadfile",
    "collectgarbage",
    "getfenv",
    "setfenv",
    "debug",
    "os",
    "coroutine",
    "utf8",
];

const UNSUPPORTED_METAMETHODS: &[&str] = &[
    "__newindex",
    "__call",
    "__add",
    "__sub",
    "__mul",
    "__div",
    "__idiv",
    "__mod",
    "__pow",
    "__unm",
    "__band",
    "__bor",
    "__bxor",
    "__bnot",
    "__shl",
    "__shr",
    "__concat",
    "__len",
    "__eq",
    "__lt",
    "__le",
    "__tostring",
    "__pairs",
    "__ipairs",
    "__gc",
    "__close",
    "__mode",
    "__metatable",
];

/// Returns `Ok(())` when `block` justifies native compilation and stays within the supported closed subset.
pub fn check_admissible(block: &Block) -> Result<(), &'static str> {
    let mut checker = Checker {
        scopes: vec![Vec::new()],
        loop_count: 0,
        func_count: 0,
        vararg_depth: 0,
    };
    checker.check_block(block)?;
    if checker.loop_count == 0 && checker.func_count < MIN_FUNCTIONS_WITHOUT_LOOP {
        return Err("chunk below native compile cost threshold");
    }
    Ok(())
}

struct Checker {
    scopes: Vec<Vec<String>>,
    loop_count: usize,
    func_count: usize,
    vararg_depth: usize,
}

impl Checker {
    fn is_shadowed(&self, name: &str) -> bool {
        self.scopes.iter().rev().any(|scope| scope.iter().any(|local| local == name))
    }

    fn declare(&mut self, name: &str) {
        if let Some(top) = self.scopes.last_mut() {
            top.push(name.to_owned());
        }
    }

    fn check_block(&mut self, block: &Block) -> Result<(), &'static str> {
        self.scopes.push(Vec::new());
        for stmt in &block.stmts {
            self.check_stmt(stmt)?;
        }
        self.scopes.pop();
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), &'static str> {
        match stmt {
            Stmt::Do { body } => self.check_block(body),
            Stmt::Assign { targets, values, .. } => self.check_assign(targets, values),
            Stmt::Local { names, values, .. } => self.check_local(names, values),
            Stmt::LocalFunc { name, func } => {
                self.declare(name);
                self.check_func_body(func)
            }
            Stmt::FuncDecl { path, method, func } => {
                self.check_func_decl_name(path, method.as_deref())?;
                self.check_func_body(func)
            }
            Stmt::Call(call) => self.check_call(call),
            Stmt::Return { values, .. } => values.iter().try_for_each(|e| self.check_expr(e)),
            _ => self.check_stmt_control(stmt),
        }
    }

    fn check_stmt_control(&mut self, stmt: &Stmt) -> Result<(), &'static str> {
        match stmt {
            Stmt::If { branches, else_block } => self.check_if(branches, else_block.as_ref()),
            Stmt::While { cond, body } => self.check_loop(Some(cond), body),
            Stmt::Repeat { body, cond } => self.check_repeat(body, cond),
            Stmt::ForNum { var, start, stop, step, body, .. } => {
                self.check_for_num(var, start, stop, step.as_ref(), body)
            }
            Stmt::ForIn { vars, iters, body, .. } => self.check_for_in(vars, iters, body),
            Stmt::Break(_) => Ok(()),
            Stmt::Label { .. } | Stmt::Goto { .. } => Err("goto/label unsupported in native tier"),
            _ => Ok(()),
        }
    }

    fn check_call(&mut self, call: &quench_lua::ast::CallExpr) -> Result<(), &'static str> {
        self.check_expr(&call.callee)?;
        call.args.iter().try_for_each(|e| self.check_expr(e))
    }

    fn check_assign(&mut self, targets: &[LValue], values: &[Expr]) -> Result<(), &'static str> {
        for lv in targets {
            match lv {
                LValue::Name { name, .. } => self.check_global_ref(name)?,
                LValue::Field { table, key, .. } => {
                    check_meta_field_name(key)?;
                    self.check_expr(table)?;
                }
                LValue::Index { table, key, .. } => {
                    self.check_expr(table)?;
                    self.check_expr(key)?;
                }
            }
        }
        values.iter().try_for_each(|e| self.check_expr(e))
    }

    fn check_local(&mut self, names: &[(String, LocalAttr)], values: &[Expr]) -> Result<(), &'static str> {
        if names.iter().any(|(_, attr)| *attr == LocalAttr::Close) {
            return Err("to-be-closed locals unsupported in native tier");
        }
        values.iter().try_for_each(|e| self.check_expr(e))?;
        for (name, _) in names {
            self.declare(name);
        }
        Ok(())
    }

    fn check_func_decl_name(&self, path: &[String], method: Option<&str>) -> Result<(), &'static str> {
        if let Some(root) = path.first() {
            self.check_global_ref(root)?;
        }
        for key in path.iter().skip(1) {
            check_meta_field_name(key)?;
        }
        if let Some(m) = method {
            check_meta_field_name(m)?;
        }
        Ok(())
    }

    fn check_if(&mut self, branches: &[(Expr, Block)], else_block: Option<&Block>) -> Result<(), &'static str> {
        for (cond, body) in branches {
            self.check_expr(cond)?;
            self.check_block(body)?;
        }
        if let Some(body) = else_block {
            self.check_block(body)?;
        }
        Ok(())
    }

    fn check_loop(&mut self, cond: Option<&Expr>, body: &Block) -> Result<(), &'static str> {
        self.loop_count += 1;
        if let Some(c) = cond {
            self.check_expr(c)?;
        }
        self.check_block(body)
    }

    fn check_repeat(&mut self, body: &Block, cond: &Expr) -> Result<(), &'static str> {
        self.loop_count += 1;
        self.scopes.push(Vec::new());
        for stmt in &body.stmts {
            self.check_stmt(stmt)?;
        }
        self.check_expr(cond)?;
        self.scopes.pop();
        Ok(())
    }

    fn check_for_num(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &Block,
    ) -> Result<(), &'static str> {
        self.loop_count += 1;
        self.check_expr(start)?;
        self.check_expr(stop)?;
        if let Some(s) = step {
            self.check_expr(s)?;
        }
        self.scopes.push(vec![var.to_owned()]);
        let res = self.check_block(body);
        self.scopes.pop();
        res
    }

    fn check_for_in(&mut self, vars: &[String], iters: &[Expr], body: &Block) -> Result<(), &'static str> {
        self.loop_count += 1;
        iters.iter().try_for_each(|e| self.check_expr(e))?;
        self.scopes.push(vars.to_vec());
        let res = self.check_block(body);
        self.scopes.pop();
        res
    }

    fn check_func_body(&mut self, func: &quench_lua::ast::FuncBody) -> Result<(), &'static str> {
        self.func_count += 1;
        self.scopes.push(func.params.clone());
        if func.variadic {
            self.vararg_depth += 1;
        }
        let res = self.check_block(&func.body);
        if func.variadic {
            self.vararg_depth -= 1;
        }
        self.scopes.pop();
        res
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<(), &'static str> {
        match expr {
            Expr::Int(n, _) => check_i48(*n),
            Expr::Unary { op: UnOp::Neg, expr: inner, .. } => self.check_neg(inner),
            Expr::Unary { expr: inner, .. } | Expr::Paren(inner, _) => self.check_expr(inner),
            Expr::Binary { left, right, .. } => {
                self.check_expr(left)?;
                self.check_expr(right)
            }
            Expr::Vararg(_) => Err("vararg unsupported in native tier"),
            Expr::Name(name, _) => self.check_global_ref(name),
            Expr::Nil(_) | Expr::Bool(..) | Expr::Float(..) | Expr::Str(..) => Ok(()),
            _ => self.check_expr_compound(expr),
        }
    }

    fn check_expr_compound(&mut self, expr: &Expr) -> Result<(), &'static str> {
        match expr {
            Expr::Table { fields, .. } => fields.iter().try_for_each(|f| self.check_field(f)),
            Expr::Function(fb) => self.check_func_body(fb),
            Expr::Call(call) => self.check_call(call),
            Expr::Field { table, key, .. } => {
                check_meta_field_name(key)?;
                self.check_expr(table)
            }
            Expr::Index { table, key, .. } => {
                self.check_expr(table)?;
                self.check_expr(key)
            }
            _ => Ok(()),
        }
    }

    fn check_neg(&mut self, inner: &Expr) -> Result<(), &'static str> {
        if let Expr::Int(n, _) = inner {
            let neg = n.checked_neg().ok_or("integer literal overflow")?;
            return check_i48(neg);
        }
        self.check_expr(inner)
    }

    fn check_field(&mut self, field: &TableField) -> Result<(), &'static str> {
        match field {
            TableField::Positional(e) => self.check_expr(e),
            TableField::Named(key, e) => {
                check_meta_field_name(key)?;
                self.check_expr(e)
            }
            TableField::Indexed(k, v) => {
                self.check_expr(k)?;
                self.check_expr(v)
            }
        }
    }

    fn check_global_ref(&self, name: &str) -> Result<(), &'static str> {
        if !self.is_shadowed(name) && REJECTED_GLOBALS.contains(&name) {
            return Err("unsupported dynamic/host global in native tier");
        }
        Ok(())
    }
}

fn check_i48(n: i64) -> Result<(), &'static str> {
    if (I48_MIN..=I48_MAX).contains(&n) {
        Ok(())
    } else {
        Err("integer literal outside 48-bit native range")
    }
}

fn check_meta_field_name(key: &str) -> Result<(), &'static str> {
    if UNSUPPORTED_METAMETHODS.contains(&key) {
        Err("unsupported Lua metamethod in native tier")
    } else {
        Ok(())
    }
}
