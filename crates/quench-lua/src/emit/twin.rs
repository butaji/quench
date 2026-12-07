//! Generator twins: Lua coroutines are stackful, JavaScript generators are not, so a function
//! that may be suspended inside a coroutine also exists as a generator in the same scope (sharing
//! its upvalues), attached to the plain function as `[$Y]`. A twin calls a callee's twin with
//! `yield*`, so a `coroutine.yield` (whose own twin is a JS `yield`) suspends every twin frame
//! up to the `resume` that drives the coroutine. A callee without a twin (the library, pcall,
//! metamethod dispatch) runs as a plain call, and a yield reached through it is Lua 5.1's
//! "attempt to yield across metamethod/C-call boundary".

use super::Emitter;
use crate::ast::Function;
use crate::modes::Modes;
use crate::Error;

impl Emitter<'_> {
    /// Lower a function to a JavaScript function expression; with twins on, one that calls out
    /// carries its generator twin (`$twin(plain, generator)`).
    pub fn function(&mut self, function: &Function) -> Result<String, Error> {
        let creator = self.creator_environment();
        let plain = self.lower_function(function, false)?;
        if !(self.options.modes.has(Modes::TWINS) && function.calls) {
            return Ok(self.closure(plain, &creator));
        }
        let generator = self.lower_function(function, true)?;
        Ok(self.closure(format!("$twin({plain}, {generator})"), &creator))
    }

    /// A chunk run by the host (`$run`, `require`), which no coroutine can suspend.
    pub fn chunk(&mut self, chunk: &Function) -> Result<String, Error> {
        let creator = self.creator_environment();
        let plain = self.lower_function(chunk, false)?;
        Ok(self.closure(plain, &creator))
    }

    /// The call `callee(args)`. Inside a twin, a callee with a twin runs as `yield*` of it,
    /// any other as a plain call; `args` are evaluated once either way.
    pub(super) fn invoke(&mut self, callee: &str, args: &str) -> String {
        if !self.frames.last().is_some_and(|frame| frame.generator) {
            return format!("{callee}({args})");
        }
        let (f, twin, result) = (self.temp(), self.temp(), self.temp());
        format!(
            "({f} = {callee}, {twin} = {f}?.[$Y], {result} = ({twin} ?? {f})({args}), {twin} === undefined ? {result} : yield* {result})"
        )
    }
}
