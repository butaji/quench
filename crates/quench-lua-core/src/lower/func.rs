//! Function values: `(fn (args) (lua-unwind (reset body)))`.

use quench_core::term::T;
use quench_lua_syntax::ast::Block;

use super::{analysis, FuncCtx, Lowered, Lowerer, Tail};

impl Lowerer<'_> {
    /// A function value. Its one parameter is the argument list; `return` escapes to the reset,
    /// and an error payload the body receives is escaped further (`lua-unwind`).
    pub(crate) fn function(&mut self, params: &[String], variadic: bool, body: &Block) -> Lowered<T> {
        let args = self.fresh("args");
        let saved_loops = std::mem::take(&mut self.loops);
        let mark = self.scope_mark();
        let vararg = variadic.then(|| self.fresh("va"));
        let frame = analysis::frame(params, body);
        self.funcs.push(FuncCtx { vararg, frame });
        let inner = self.function_body(params, vararg, args, body);
        self.funcs.pop();
        self.scope_truncate(mark);
        self.loops = saved_loops;
        let inner = inner?;
        let reset = self.app("reset", &[inner]);
        let unwind = self.app("lua-unwind", &[reset]);
        let params_list = self.list(&[args]);
        Ok(self.app("fn", &[params_list, unwind]))
    }

    /// The body with its parameters and varargs bound: the argument list is `args`.
    fn function_body(&mut self, params: &[String], vararg: Option<T>, args: T, body: &Block) -> Lowered<T> {
        let mut binds = Vec::with_capacity(params.len());
        for (i, name) in params.iter().enumerate() {
            let cell = self.needs_cell(name);
            let local = self.declare(name, cell);
            let index = self.int(i64::try_from(i).unwrap_or(i64::MAX));
            let init = self.app("lua-arg", &[args, index]);
            binds.push((local, init));
        }
        let mut term = self.block(&body.stmts, Tail::Nil)?;
        for (local, init) in binds.into_iter().rev() {
            term = self.bind(&local, init, term);
        }
        if let Some(va) = vararg {
            let skip = self.int(i64::try_from(params.len()).unwrap_or(i64::MAX));
            let rest = self.app("lua-drop", &[args, skip]);
            term = self.let1(va, rest, term);
        }
        Ok(term)
    }
}
