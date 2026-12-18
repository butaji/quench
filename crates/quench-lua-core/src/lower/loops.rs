//! Loops. The loop's state is the outer plain locals its body assigns (`names`): they are
//! parameters of the loop step, so each iteration sees their values under their own bindings,
//! and the recursive call passes their new values. A loop's result is `(done . state)`: a normal
//! exit yields the final state. A loop whose body has a `break` runs under a reset, which takes
//! that `break`'s `(done . state)`; without a `break` no reset is needed, and a `return` or an
//! error escapes past the loop to the enclosing reset.
//!
//! The loop itself is `((fn (lp) (lp lp inits...)) (fn (lp state...) body))`, where body ends by
//! calling `(lp lp next...)` to run the next iteration. That call is in tail position, so the
//! machine's frame stack does not grow with the iteration count. A numeric `for` is the same
//! step with the control value, the iterations left, the limit and the step as its first
//! parameters (`for_entry` enters an int or a float loop). A generic `for` calls a DSL driver
//! (`lua-for-in`) that calls the Lua body once per iteration with the state as a list, and
//! returns the final state.

use quench_core::term::T;
use quench_lua_syntax::ast::{Block, Expr, UnOp};

use super::{LoopCtx, Lowered, Lowerer, Tail};

/// An integer literal, possibly negated: a loop whose start and step are such literals is an int
/// loop, so its entry needs no test.
fn is_int_literal(e: &Expr) -> bool {
    match e {
        Expr::Int(..) => true,
        Expr::Unary { op: UnOp::Neg, expr, .. } => matches!(**expr, Expr::Int(..)),
        _ => false,
    }
}

/// The slots of the iterator triple a generic `for` evaluates to: function, state, control.
const ITER_FN: i64 = 0;
const ITER_STATE: i64 = 1;
const ITER_CTRL: i64 = 2;

impl Lowerer<'_> {
    /// Runs `f` as a loop body over `names`: `break` in it exits with that state. Also returns
    /// whether the body has a `break` for this loop.
    fn in_loop<X>(&mut self, names: &[String], f: impl FnOnce(&mut Self) -> Lowered<X>) -> Lowered<(X, bool)> {
        self.loops.push(LoopCtx { names: names.to_vec(), breaks: false });
        let out = f(self);
        let breaks = self.loops.pop().is_some_and(|l| l.breaks);
        out.map(|x| (x, breaks))
    }

    /// `(list values...)` of the current values of the names, or nil when there are none.
    pub(crate) fn state_list(&mut self, names: &[String]) -> T {
        if names.is_empty() {
            return self.nil();
        }
        let values: Vec<T> = names.iter().map(|n| self.current(n)).collect();
        self.runtime_list(&values)
    }

    /// The recursive call of a loop step, with the current state of the names.
    pub(crate) fn again(&mut self, lp: T, names: &[String]) -> T {
        let mut call = vec![lp, lp];
        call.extend(names.iter().map(|n| self.current(n)));
        self.list(&call)
    }

    /// `(cons 'done state)`: a loop's result at its exit, with the current state.
    pub(crate) fn done_state(&mut self, names: &[String]) -> T {
        let state = self.state_list(names);
        let done = self.loop_done();
        self.app("cons", &[done, state])
    }

    /// Fresh symbols for the names, each brought into scope as a plain local.
    fn bind_params(&mut self, names: &[String]) -> Vec<T> {
        names
            .iter()
            .map(|name| {
                let sym = self.fresh("s");
                self.push_local(name, sym);
                sym
            })
            .collect()
    }

    /// `(lp lp inits...)`: the first call of a loop step, with its initial values.
    fn enter(&mut self, lp: T, inits: &[T]) -> T {
        let mut call = vec![lp, lp];
        call.extend_from_slice(inits);
        self.list(&call)
    }

    /// `((fn (lp) entry) step)`: runs the entry of a loop step, which starts the loop.
    fn driver(&mut self, lp: T, entry: T, step: T) -> T {
        let driver_params = self.list(&[lp]);
        let driver = self.app("fn", &[driver_params, entry]);
        self.list(&[driver, step])
    }

    /// A loop started with `inits`: `((fn (lp) (lp lp inits...)) (fn (lp params...) body))`.
    fn recur(&mut self, lp: T, params: &[T], inits: &[T], body: T) -> T {
        let step = self.step_closure(lp, params, body);
        let entry = self.enter(lp, inits);
        self.driver(lp, entry, step)
    }

    /// `(fn (lp params...) body)`: a loop step, which recurs through its own `lp`.
    fn step_closure(&mut self, lp: T, params: &[T], body: T) -> T {
        let mut formals = vec![lp];
        formals.extend_from_slice(params);
        let formal_list = self.list(&formals);
        self.app("fn", &[formal_list, body])
    }

    /// `(let ((sym (lua-arg list j)) ...) body)`: binds each symbol to an item of a state list.
    fn unpack(&mut self, syms: &[T], list: T, body: T) -> T {
        let mut out = body;
        for (j, sym) in syms.iter().enumerate().rev() {
            let index = self.int(i64::try_from(j).unwrap_or(i64::MAX));
            let item = self.app("lua-arg", &[list, index]);
            out = self.let1(*sym, item, out);
        }
        out
    }

    /// A loop's result. A loop with a `break` runs under a reset, which takes the `(done . state)`
    /// result, or a `break`'s state. Without a `break` the loop's value is that result already, and
    /// a `return` or an error escapes to the enclosing reset.
    fn checked(&mut self, looped: T, breaks: bool) -> T {
        if !breaks {
            return looped;
        }
        let r = self.fresh("r");
        let reset = self.app("reset", &[looped]);
        let is_done = self.app("lua-loop-done?", &[r]);
        let k = self.escape_k();
        let escape = self.app("shift", &[k, r]);
        let test = self.app("if", &[is_done, r, escape]);
        self.let1(r, reset, test)
    }

    pub(crate) fn while_loop(&mut self, cond: &Expr, body: &Block, names: &[String]) -> Lowered<T> {
        let inits = self.currents(names);
        let lp = self.fresh("lp");
        let mark = self.scope_mark();
        let params = self.bind_params(names);
        let test = self.expr(cond)?;
        let (inner, breaks) = self.in_loop(names, |me| me.block(&body.stmts, Tail::Recur(lp, names)))?;
        let done = self.done_state(names);
        self.scope_truncate(mark);
        let iteration = self.app("if", &[test, inner, done]);
        let looped = self.recur(lp, &params, &inits, iteration);
        Ok(self.checked(looped, breaks))
    }

    pub(crate) fn repeat_loop(&mut self, body: &Block, cond: &Expr, names: &[String]) -> Lowered<T> {
        let inits = self.currents(names);
        let lp = self.fresh("lp");
        let mark = self.scope_mark();
        let params = self.bind_params(names);
        let (iteration, breaks) = self.in_loop(names, |me| me.block(&body.stmts, Tail::Until(cond, lp, names)))?;
        self.scope_truncate(mark);
        let looped = self.recur(lp, &params, &inits, iteration);
        Ok(self.checked(looped, breaks))
    }

    /// `for var = start, stop, step do body end`. The loop is a step closure like a while loop's:
    /// its parameters are the control value, the iterations left, the limit and the step, then
    /// the state, and it recurs through itself. The start, limit and step are checked once; the
    /// entry picks the int or the float loop (`for_entry`).
    pub(crate) fn for_num(
        &mut self,
        var: &str,
        start: &Expr,
        stop: &Expr,
        step: Option<&Expr>,
        body: &Block,
        names: &[String],
    ) -> Lowered<T> {
        let s = self.expr(start)?;
        let l = self.expr(stop)?;
        let st = match step {
            Some(e) => self.expr(e)?,
            None => self.int(1),
        };
        let (ts, tl, tst) = (self.fresh("start"), self.fresh("limit"), self.fresh("step"));
        let check = self.app("lua-for-check", &[ts, tl, tst]);
        let states = self.currents(names);
        let lp = self.fresh("lp");
        let control = [self.fresh("i"), self.fresh("left"), self.fresh("lim"), self.fresh("step")];
        let (closure, breaks) = self.for_step(var, lp, control, body, names)?;
        let int_known = is_int_literal(start) && step.is_none_or(is_int_literal);
        let looped = self.for_entry(lp, closure, [ts, tl, tst], &states, int_known);
        let with_start = self.for_bounds([ts, tl, tst], [s, l, st], check, looped);
        Ok(self.checked(with_start, breaks))
    }

    /// The step closure of a numeric for: the loop variable is bound to the control value, then
    /// the body runs and the step recurs. Also returns whether the body has a `break`.
    fn for_step(&mut self, var: &str, lp: T, control: [T; 4], body: &Block, names: &[String]) -> Lowered<(T, bool)> {
        let mark = self.scope_mark();
        let cell = self.needs_cell(var);
        let local = self.declare(var, cell);
        let params = self.bind_params(names);
        let (inner, breaks) = self.in_loop(names, |me| me.block(&body.stmts, Tail::Yield(names)))?;
        let done = self.done_state(names);
        self.scope_truncate(mark);
        let iteration = self.for_iteration(lp, control, names.len(), inner, done);
        let bound = self.bind(&local, control[0], iteration);
        let mut formals = control.to_vec();
        formals.extend(params);
        Ok((self.step_closure(lp, &formals, bound), breaks))
    }

    /// The start, limit and step of a numeric for, bound around its loop, after its `check`.
    fn for_bounds(&mut self, [ts, tl, tst]: [T; 3], [s, l, st]: [T; 3], check: T, looped: T) -> T {
        let with_check = self.app("do", &[check, looped]);
        let with_step = self.let1(tst, st, with_check);
        let with_limit = self.let1(tl, l, with_step);
        self.let1(ts, s, with_limit)
    }

    /// The entry of a numeric for, decided once at loop entry as Lua 5.4 does. A loop whose
    /// start and step are int literals enters the int loop directly. Otherwise the entry tests
    /// the start and the step with `int?`: an int loop enters with an int control value, an int
    /// count and an int limit, so the partial evaluator types the step's arithmetic as int; any
    /// other loop enters the float loop with float control values. Each arm is its own call of
    /// the step, so the step is specialized once per arm.
    fn for_entry(&mut self, lp: T, step: T, [ts, tl, tst]: [T; 3], states: &[T], int_known: bool) -> T {
        let int = self.int_entry(lp, step, [ts, tl, tst], states);
        if int_known {
            return int;
        }
        let float = self.float_entry(lp, step, [ts, tl, tst], states);
        let step_int = self.app("int?", &[tst]);
        let int_step = self.app("if", &[step_int, int, float]);
        let start_int = self.app("int?", &[ts]);
        self.app("if", &[start_int, int_step, float])
    }

    /// Enters an int loop: the control value is the start, the count of iterations after the
    /// first is `lua-for-int-left`, and the limit is `lua-for-ilimit`.
    fn int_entry(&mut self, lp: T, step: T, [ts, tl, tst]: [T; 3], states: &[T]) -> T {
        let left = self.app("lua-for-int-left", &[ts, tl, tst]);
        let lim = self.app("lua-for-ilimit", &[tl, tst]);
        let mut inits = vec![ts, left, lim, tst];
        inits.extend_from_slice(states);
        let entry = self.enter(lp, &inits);
        self.driver(lp, entry, step)
    }

    /// Enters a float loop: the control value and the limit and step are floats; no count is
    /// kept (the float test uses the limit).
    fn float_entry(&mut self, lp: T, step: T, [ts, tl, tst]: [T; 3], states: &[T]) -> T {
        let start = self.app("f64", &[ts]);
        let zero = self.int(0);
        let lim = self.app("f64", &[tl]);
        let step_f = self.app("f64", &[tst]);
        let mut inits = vec![start, zero, lim, step_f];
        inits.extend_from_slice(states);
        let entry = self.enter(lp, &inits);
        self.driver(lp, entry, step)
    }

    /// One iteration of a numeric-for step: while `lua-for-more?` holds, runs `inner` (the body,
    /// whose value is the state of `states` names) and recurs with the next control values and
    /// that state, unpacked from its list; otherwise it is `done`.
    fn for_iteration(&mut self, lp: T, control: [T; 4], states: usize, inner: T, done: T) -> T {
        let [i, left, lim, step] = control;
        let next_syms: Vec<T> = (0..states).map(|_| self.fresh("s")).collect();
        let one = self.int(1);
        let next_i = self.app("+", &[i, step]);
        let next_left = self.app("-", &[left, one]);
        let mut call = vec![lp, lp, next_i, next_left, lim, step];
        call.extend_from_slice(&next_syms);
        let again = self.list(&call);
        let r = self.fresh("r");
        let advance = self.unpack(&next_syms, r, again);
        let then_arm = self.let1(r, inner, advance);
        let more = self.app("lua-for-more?", &[i, left, lim, step]);
        self.app("if", &[more, then_arm, done])
    }

    /// `for names in explist do body end`. The body is a DSL function of the iterator's
    /// result list and the state; each name is bound to its element.
    pub(crate) fn for_in(&mut self, names: &[String], iters: &[Expr], body: &Block, state: &[String]) -> Lowered<T> {
        let values = self.explist(iters)?;
        let tv = self.fresh("iter");
        let f = self.nth(tv, ITER_FN);
        let s = self.nth(tv, ITER_STATE);
        let c = self.nth(tv, ITER_CTRL);
        let r = self.fresh("r");
        let state0 = self.state_list(state);
        let state_param = self.fresh("st");
        let mark = self.scope_mark();
        let mut locals = Vec::with_capacity(names.len());
        for name in names {
            let cell = self.needs_cell(name);
            locals.push(self.declare(name, cell));
        }
        let syms = self.bind_params(state);
        let (inner, breaks) = self.in_loop(state, |me| me.block(&body.stmts, Tail::Yield(state)))?;
        self.scope_truncate(mark);
        let mut bound = self.unpack(&syms, state_param, inner);
        for (i, local) in locals.iter().enumerate().rev() {
            let init = self.nth(r, i64::try_from(i).unwrap_or(i64::MAX));
            bound = self.bind(local, init, bound);
        }
        let params = self.list(&[r, state_param]);
        let closure = self.app("fn", &[params, bound]);
        let drive = self.app("lua-for-in", &[f, s, c, closure, state0]);
        let done = self.loop_done();
        let run = self.app("cons", &[done, drive]);
        let with_values = self.let1(tv, values, run);
        Ok(self.checked(with_values, breaks))
    }

    /// `(lua-arg list i)`: element i of a list value, nil past its end.
    fn nth(&mut self, list: T, i: i64) -> T {
        let index = self.int(i);
        self.app("lua-arg", &[list, index])
    }

    /// The current values of the names, as code terms.
    fn currents(&mut self, names: &[String]) -> Vec<T> {
        names.iter().map(|n| self.current(n)).collect()
    }
}
