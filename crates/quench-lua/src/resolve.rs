//! Lexical scoping (manual §2.6): binds every name to the local declaration that encloses
//! it, giving each declaration a unique slot, or marks it global.

use crate::ast::{Block, CompatArg, Expr, Field, Function, Stat, Var};

/// The name of a vararg function's implicit local (5.1 `LUA_COMPAT_VARARG`).
const COMPAT_ARG: &str = "arg";

#[derive(Default)]
struct Resolver {
    /// Visible locals, innermost last; a block's scope starts at its recorded length.
    scope: Vec<Var>,
    next_slot: u32,
    /// The enclosing functions, innermost last.
    functions: Vec<Usage>,
}

/// What a function's body uses from outside its own locals.
#[derive(Default)]
struct Usage {
    /// Its first slot: every slot below it is an upvalue inside it.
    first_slot: u32,
    /// The outer slots it captures (`nups`).
    captured: Vec<u32>,
    /// The slot of its local `arg`, when it is a vararg function other than a chunk.
    arg: Option<u32>,
    arg_referenced: bool,
    names_vararg: bool,
}

/// Resolve a chunk in place; returns the number of slots used. A chunk is a vararg function
/// without the local `arg` (`lparser.c` `open_func`).
pub fn resolve(chunk: &mut Function) -> u32 {
    let mut resolver = Resolver::default();
    resolver.functions.push(Usage::default());
    resolver.block(&mut chunk.body);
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
        function.first_slot = self.next_slot;
        for param in &mut function.params {
            self.declare(param);
        }
        let mut arg = Var { name: COMPAT_ARG.into(), slot: 0 };
        if function.vararg {
            self.declare(&mut arg);
        }
        let arg_slot = function.vararg.then_some(arg.slot);
        self.functions.push(Usage { first_slot: function.first_slot, arg: arg_slot, ..Usage::default() });
        self.block(&mut function.body);
        let usage = self.functions.pop().expect("pushed above");
        if usage.arg_referenced {
            function.compat_arg = Some(CompatArg { var: arg, packs: !usage.names_vararg });
        }
        function.upvalues = u32::try_from(usage.captured.len()).expect("captures are bounded by slots");
        self.scope.truncate(mark);
    }

    /// A reference to `slot` from the innermost function: every function between it and the
    /// slot's declaration captures the slot.
    fn capture(&mut self, slot: u32) {
        for usage in self.functions.iter_mut().rev().take_while(|usage| usage.first_slot > slot) {
            if !usage.captured.contains(&slot) {
                usage.captured.push(slot);
            }
        }
    }

    /// The local `name` denotes, or the global; the reference is recorded as a capture, and
    /// as a use of some function's local `arg`.
    fn name(&mut self, name: String) -> Expr {
        let Some(var) = self.scope.iter().rev().find(|var| var.name == name).cloned() else {
            return Expr::Global(name);
        };
        self.capture(var.slot);
        if var.name == COMPAT_ARG {
            if let Some(usage) = self.functions.iter_mut().rev().find(|u| u.arg == Some(var.slot)) {
                usage.arg_referenced = true;
            }
        }
        Expr::Local(var)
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
            Stat::GenericFor(vars, exprs, body, _) => {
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
            Expr::Name(name) => *expr = self.name(std::mem::take(name)),
            Expr::Vararg => self.functions.last_mut().expect("inside a function").names_vararg = true,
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
            Expr::Table(fields) => fields.iter_mut().for_each(|field| self.field(field)),
            _ => {}
        }
    }

    fn field(&mut self, field: &mut Field) {
        match field {
            Field::Positional(value) => self.expr(value),
            Field::Named(key, value) => {
                self.expr(key);
                self.expr(value);
            }
        }
    }
}
