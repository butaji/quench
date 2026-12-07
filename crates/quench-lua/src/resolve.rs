//! Lexical scoping (manual §2.6): binds every name to the local declaration that encloses
//! it, giving each declaration a unique slot, or marks it global.

use crate::ast::{Block, Expr, Field, Function, Stat, Var};

#[derive(Default)]
struct Resolver {
    /// Visible locals, innermost last; a block's scope starts at its recorded length.
    scope: Vec<Var>,
    next_slot: u32,
}

/// Resolve a chunk in place; returns the number of slots used.
pub fn resolve(chunk: &mut Function) -> u32 {
    let mut resolver = Resolver::default();
    resolver.function(chunk);
    resolver.next_slot
}

impl Resolver {
    fn declare(&mut self, var: &mut Var) {
        var.slot = self.next_slot;
        self.next_slot += 1;
        self.scope.push(var.clone());
    }

    fn function(&mut self, function: &mut Function) {
        let mark = self.scope.len();
        for param in &mut function.params {
            self.declare(param);
        }
        self.block(&mut function.body);
        self.scope.truncate(mark);
    }

    fn block(&mut self, block: &mut Block) {
        let mark = self.scope.len();
        self.block_contents(block);
        self.scope.truncate(mark);
    }

    fn block_contents(&mut self, block: &mut Block) {
        for stat in &mut block.stats {
            self.stat(stat);
        }
        for expr in block.ret.iter_mut().flatten() {
            self.expr(expr);
        }
    }

    fn stat(&mut self, stat: &mut Stat) {
        match stat {
            Stat::Expr(expr) => self.expr(expr),
            Stat::Assign(targets, exprs) => {
                exprs.iter_mut().for_each(|e| self.expr(e));
                targets.iter_mut().for_each(|e| self.expr(e));
            }
            Stat::Local(vars, exprs) => {
                exprs.iter_mut().for_each(|e| self.expr(e));
                vars.iter_mut().for_each(|v| self.declare(v));
            }
            Stat::LocalFunction(var, function) => {
                self.declare(var);
                self.function(function);
            }
            Stat::Do(body) => self.block(body),
            Stat::While(cond, body) => {
                self.expr(cond);
                self.block(body);
            }
            Stat::Repeat(body, cond) => {
                let mark = self.scope.len();
                self.block_contents(body);
                self.expr(cond);
                self.scope.truncate(mark);
            }
            Stat::If(arms, otherwise) => {
                for (cond, body) in arms {
                    self.expr(cond);
                    self.block(body);
                }
                otherwise.iter_mut().for_each(|b| self.block(b));
            }
            _ => self.loop_stat(stat),
        }
    }

    fn loop_stat(&mut self, stat: &mut Stat) {
        let mark = self.scope.len();
        match stat {
            Stat::NumericFor(var, start, limit, step, body) => {
                self.expr(start);
                self.expr(limit);
                step.iter_mut().for_each(|s| self.expr(s));
                self.declare(var);
                self.block(body);
            }
            Stat::GenericFor(vars, exprs, body) => {
                exprs.iter_mut().for_each(|e| self.expr(e));
                vars.iter_mut().for_each(|v| self.declare(v));
                self.block(body);
            }
            _ => {}
        }
        self.scope.truncate(mark);
    }

    fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Name(name) => {
                let name = std::mem::take(name);
                *expr = match self.scope.iter().rev().find(|var| var.name == name) {
                    Some(var) => Expr::Local(var.clone()),
                    None => Expr::Global(name),
                };
            }
            Expr::Function(function) => self.function(function),
            Expr::Index(object, key) => {
                self.expr(object);
                self.expr(key);
            }
            Expr::Call(callee, args) | Expr::Method(callee, _, args) => {
                self.expr(callee);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::Binary(_, left, right) => {
                self.expr(left);
                self.expr(right);
            }
            Expr::Unary(_, operand) | Expr::Paren(operand) => self.expr(operand),
            Expr::Table(fields) => fields.iter_mut().for_each(|field| match field {
                Field::Positional(value) => self.expr(value),
                Field::Named(key, value) => {
                    self.expr(key);
                    self.expr(value);
                }
            }),
            _ => {}
        }
    }
}
