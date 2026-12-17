//! Function values: `(fn (p1 ... pn) (lua-unwind (reset body)))` for a fixed parameter list,
//! `(fn args (let ((list (lua-args args)) ...) ...))` for a vararg or a long list.

use quench_core::term::T;
use quench_lua_syntax::ast::Block;

use super::{analysis, FuncCtx, Lowered, Lowerer, Tail};

/// Parameter lists up to this length are positional; a longer one binds from the list `args`.
/// Calls to a fixed callee spread over its count, which the arms of `lua-spread` (dsl/lua.qc) cover.
pub(crate) const MAX_FIXED_PARAMS: usize = 4;

impl Lowerer<'_> {
    /// A function value. `return` escapes to the reset, and an error payload the body receives is
    /// escaped further (`lua-unwind`).
    pub(crate) fn function(&mut self, params: &[String], variadic: bool, body: &Block) -> Lowered<T> {
        let positional = !variadic && params.len() <= MAX_FIXED_PARAMS;
        let formals: Vec<T> = if positional {
            params.iter().map(|p| self.fresh(&format!("{p}_arg"))).collect()
        } else {
            vec![self.fresh("args")]
        };
        let saved_loops = std::mem::take(&mut self.loops);
        let mark = self.scope_mark();
        let vararg = variadic.then(|| self.fresh("va"));
        let frame = analysis::frame(params, body);
        self.funcs.push(FuncCtx { vararg, frame });
        let inner = self.function_body(params, vararg, &formals, positional, body);
        self.funcs.pop();
        self.scope_truncate(mark);
        self.loops = saved_loops;
        let inner = inner?;
        let reset = self.app("reset", &[inner]);
        let unwind = self.app("lua-unwind", &[reset]);
        let head = if positional { self.list(&formals) } else { formals[0] };
        Ok(self.app("fn", &[head, unwind]))
    }

    /// The body with its parameters and varargs bound: a positional parameter is its formal; the
    /// others are items of the argument list, which `lua-args` unpacks from a spread (lua/lua.qc).
    fn function_body(
        &mut self,
        params: &[String],
        vararg: Option<T>,
        formals: &[T],
        positional: bool,
        body: &Block,
    ) -> Lowered<T> {
        let list = self.fresh("list");
        let mut binds = Vec::with_capacity(params.len());
        for (i, name) in params.iter().enumerate() {
            let cell = self.needs_cell(name);
            let local = self.declare(name, cell);
            let init = if positional {
                formals[i]
            } else {
                let index = self.int(i64::try_from(i).unwrap_or(i64::MAX));
                self.app("lua-arg", &[list, index])
            };
            binds.push((local, init));
        }
        let mut term = self.block(&body.stmts, Tail::Nil)?;
        for (local, init) in binds.into_iter().rev() {
            term = self.bind(&local, init, term);
        }
        if let Some(va) = vararg {
            let skip = self.int(i64::try_from(params.len()).unwrap_or(i64::MAX));
            let rest = self.app("lua-drop", &[list, skip]);
            term = self.let1(va, rest, term);
        }
        if !positional {
            let unpacked = self.app("lua-args", &[formals[0]]);
            term = self.let1(list, unpacked, term);
        }
        Ok(term)
    }
}
