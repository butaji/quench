//! Loops. Each loop runs under its own reset. `break` shifts the marker `done` to that reset;
//! a loop that finishes normally also yields `done`. Any other value that reaches the reset (a
//! `return`'s results, or an error payload) is escaped on to the enclosing reset.
//!
//! The loop itself is `((fn (lp) (lp lp)) (fn (lp) body))`, where body ends by calling
//! `(lp lp)` to run the next iteration. That call is in tail position, so the machine's frame
//! stack does not grow with the iteration count. Numeric and generic `for` call a DSL driver
//! (`lua-for-num`, `lua-for-in`) that calls the Lua body once per iteration.

use quench_core::term::T;
use quench_lua_syntax::ast::{Block, Expr};

use super::{Lowered, Lowerer, Tail};

/// The slots of the iterator triple a generic `for` evaluates to: function, state, control.
const ITER_FN: i64 = 0;
const ITER_STATE: i64 = 1;
const ITER_CTRL: i64 = 2;

impl Lowerer<'_> {
    /// Runs `f` one loop level deeper: `break` is allowed in it.
    fn in_loop<X>(&mut self, f: impl FnOnce(&mut Self) -> Lowered<X>) -> Lowered<X> {
        let depth = self.loop_depth();
        self.set_loop_depth(depth + 1);
        let out = f(self);
        self.set_loop_depth(depth);
        out
    }

    /// `((fn (lp) (lp lp)) (fn (lp) body))`: runs body, which recurs through `(lp lp)`.
    fn recur(&mut self, lp: T, body: T) -> T {
        let params = self.list(&[lp]);
        let self_call = self.list(&[lp, lp]);
        let driver = self.app("fn", &[params, self_call]);
        let step = self.app("fn", &[params, body]);
        self.list(&[driver, step])
    }

    /// Runs a loop under a reset. `done` is the statement's value; any other value escapes.
    fn checked(&mut self, looped: T) -> T {
        let r = self.fresh("r");
        let reset = self.app("reset", &[looped]);
        let done = self.loop_done();
        let is_done = self.app("eq", &[r, done]);
        let k = self.escape_k();
        let escape = self.app("shift", &[k, r]);
        let nil = self.nil();
        let test = self.app("if", &[is_done, nil, escape]);
        self.let1(r, reset, test)
    }

    pub(crate) fn while_loop(&mut self, cond: &Expr, body: &Block) -> Lowered<T> {
        let test = self.expr(cond)?;
        let lp = self.fresh("lp");
        let inner = self.in_loop(|me| me.block(&body.stmts, Tail::Nil))?;
        let again = self.list(&[lp, lp]);
        let step_body = self.app("do", &[inner, again]);
        let done = self.loop_done();
        let iteration = self.app("if", &[test, step_body, done]);
        let looped = self.recur(lp, iteration);
        Ok(self.checked(looped))
    }

    pub(crate) fn repeat_loop(&mut self, body: &Block, cond: &Expr) -> Lowered<T> {
        let lp = self.fresh("lp");
        let iteration = self.in_loop(|me| me.block(&body.stmts, Tail::Until(cond, lp)))?;
        let looped = self.recur(lp, iteration);
        Ok(self.checked(looped))
    }

    /// `for var = start, stop, step do body end`. The three expressions are evaluated once,
    /// in order; the body is a DSL function of the control value.
    pub(crate) fn for_num(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &Block,
    ) -> Lowered<T> {
        let s = self.expr(start)?;
        let l = self.expr(stop)?;
        let st = match step {
            Some(e) => self.expr(e)?,
            None => self.int(1),
        };
        let (ts, tl, tst) = (self.fresh("start"), self.fresh("limit"), self.fresh("step"));
        let param = self.fresh("i");
        let mark = self.scope_mark();
        let cell = self.is_assigned(var);
        let local = self.declare(var, cell);
        let inner = self.in_loop(|me| me.block(&body.stmts, Tail::Nil));
        self.scope_truncate(mark);
        let bound = self.bind(&local, param, inner?);
        let params = self.list(&[param]);
        let closure = self.app("fn", &[params, bound]);
        let drive = self.app("lua-for-num", &[ts, tl, tst, closure]);
        let done = self.loop_done();
        let run = self.app("do", &[drive, done]);
        let with_step = self.let1(tst, st, run);
        let with_limit = self.let1(tl, l, with_step);
        let with_start = self.let1(ts, s, with_limit);
        Ok(self.checked(with_start))
    }

    /// `for names in explist do body end`. The body is a DSL function of the iterator's
    /// result list; each name is bound to its element.
    pub(crate) fn for_in(&mut self, names: &[String], iters: &[Expr], body: &Block) -> Lowered<T> {
        let values = self.explist(iters)?;
        let tv = self.fresh("iter");
        let f = self.nth(tv, ITER_FN);
        let s = self.nth(tv, ITER_STATE);
        let c = self.nth(tv, ITER_CTRL);
        let r = self.fresh("r");
        let mark = self.scope_mark();
        let mut locals = Vec::with_capacity(names.len());
        for name in names {
            let cell = self.is_assigned(name);
            locals.push(self.declare(name, cell));
        }
        let inner = self.in_loop(|me| me.block(&body.stmts, Tail::Nil));
        self.scope_truncate(mark);
        let mut bound = inner?;
        for (i, local) in locals.iter().enumerate().rev() {
            let init = self.nth(r, i64::try_from(i).unwrap_or(i64::MAX));
            bound = self.bind(local, init, bound);
        }
        let params = self.list(&[r]);
        let closure = self.app("fn", &[params, bound]);
        let drive = self.app("lua-for-in", &[f, s, c, closure]);
        let done = self.loop_done();
        let run = self.app("do", &[drive, done]);
        let with_values = self.let1(tv, values, run);
        Ok(self.checked(with_values))
    }

    /// `(lua-arg list i)`: element i of a list value, nil past its end.
    fn nth(&mut self, list: T, i: i64) -> T {
        let index = self.int(i);
        self.app("lua-arg", &[list, index])
    }
}
