//! Native context API: stackful coroutines (`create`, `resume`, `yield`, `status`, `running`, `is_yieldable`).

use super::*;
use crate::vm::coroutine::CoroutineStep;
use crate::vm::{CoroutineResume, CoroutineStatus};

impl<'a> NativeContext<'a> {
    /// Creates a suspended coroutine over callable target `callee`.
    pub fn create_coroutine(&mut self, callee: RootId) -> Result<RootId, RootedError> {
        let target = self
            .vm
            .embedding_value(callee)
            .map_err(|error| self.error(error))?;
        let cell = self
            .vm
            .create_coroutine(target)
            .map_err(|error| self.error(error))?;
        Ok(self.scoped_value(cell))
    }

    /// Resumes suspended coroutine `co` with `args`, returning yielded or final values as roots.
    pub fn resume_coroutine(
        &mut self,
        co: RootId,
        args: &[RootId],
    ) -> Result<CoroutineResume, RootedError> {
        let co_val = self
            .vm
            .embedding_value(co)
            .map_err(|error| self.error(error))?;
        let mut resolved = smallvec::SmallVec::<[Value; 8]>::with_capacity(args.len());
        for &arg in args {
            resolved.push(
                self.vm
                    .embedding_value(arg)
                    .map_err(|error| self.error(error))?,
            );
        }
        let outcome = self
            .vm
            .resume_active_coroutine(co_val, &resolved)
            .map_err(|error| self.error(error))?;
        Ok(match outcome {
            CoroutineStep::Yielded(vals) => {
                CoroutineResume::Yielded(vals.into_iter().map(|v| self.scoped_value(v)).collect())
            }
            CoroutineStep::Returned(vals) => {
                CoroutineResume::Returned(vals.into_iter().map(|v| self.scoped_value(v)).collect())
            }
        })
    }

    /// Suspends the running coroutine, passing `values` to the `resume_coroutine` caller.
    pub fn yield_coroutine(&mut self, values: &[RootId]) -> Result<RootId, RootedError> {
        let mut resolved = smallvec::SmallVec::<[Value; 8]>::with_capacity(values.len());
        for &value in values {
            resolved.push(
                self.vm
                    .embedding_value(value)
                    .map_err(|error| self.error(error))?,
            );
        }
        let value = self
            .vm
            .yield_coroutine(&resolved)
            .map_err(|error| self.error(error))?;
        Ok(self.scoped_value(value))
    }

    /// Reads the current lifecycle status of coroutine `co`.
    pub fn coroutine_status(&mut self, co: RootId) -> Result<CoroutineStatus, RootedError> {
        let co_val = self
            .vm
            .embedding_value(co)
            .map_err(|error| self.error(error))?;
        self.vm
            .coroutine_status(co_val)
            .map_err(|error| self.error(error))
    }

    /// Returns the currently executing coroutine handle and whether it is yieldable (`(None, false)` at root).
    pub fn running_coroutine(&mut self) -> (Option<RootId>, bool) {
        let yieldable = self.vm.is_yieldable();
        let running = self
            .vm
            .running_coroutine()
            .map(|value| self.scoped_value(value));
        (running, yieldable)
    }

    /// Reports whether the active execution can yield without crossing a host boundary.
    pub fn is_yieldable(&self) -> bool {
        self.vm.is_yieldable()
    }
}
