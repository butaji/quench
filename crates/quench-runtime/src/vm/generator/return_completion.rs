//! Generator and async generator: return completion.

use super::*;

/// The narrowest handler of `function` that covers `suspended_instruction` and has a return target: its
/// target, its return slot, and the frame's `captured` flag and environment `env` for that slot.
fn innermost_return_handler(
    function: &crate::bytecode::Function,
    suspended_instruction: u32,
    captured: bool,
    env: Value,
) -> Option<(u32, u16, bool, Value)> {
    function
        .handlers
        .iter()
        .filter(|handler| {
            suspended_instruction >= handler.start && suspended_instruction < handler.end
        })
        .filter_map(|handler| {
            Some((
                handler.return_target?,
                handler.return_slot?,
                captured,
                env,
                handler.end - handler.start,
            ))
        })
        .min_by_key(|(_, _, _, _, width)| *width)
        .map(|(target, slot, captured, env, _)| (target, slot, captured, env))
}

impl Vm {
    pub(in crate::vm) fn generator_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.generator_kind(generator)?;
        if kind == IteratorKind::AsyncGenerator {
            return self.async_generator_return(p, generator, value);
        }
        if kind == IteratorKind::Generator
            && let Some((iterator, _)) = self.yield_star_iterator(generator)
        {
            return self.return_from_yield_star(p, generator, iterator, value);
        }
        if kind == IteratorKind::Generator {
            return self.complete_generator_return(p, generator, value);
        }
        self.complete_suspended_return(p, generator, value)
    }

    /// `return` on an async generator: queued behind a running request, else run now. The result is the
    /// request's promise.
    fn async_generator_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let running = self
            .generator_record_mut(generator)
            .ok_or_else(|| JsError("async generator receiver is invalid".into()))?
            .is_executing();
        if running {
            self.generator_record_mut(generator)
                .expect("async generator record exists")
                .requests
                .push_back(AsyncGeneratorRequest {
                    operation: AsyncGeneratorOperation::Return,
                    promise,
                    value,
                });
            return Ok(promise);
        }
        self.async_generator_return_ready(p, generator, value, promise)?;
        Ok(promise)
    }

    /// `return` on a suspended generator with no delegation: its suspended iterators are closed, then
    /// it completes with `value`.
    fn complete_suspended_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let continuation = {
            let Some(record) = self.generator_record_mut(generator) else {
                return Err(JsError("generator receiver is invalid".into()));
            };
            if record.is_executing() {
                return Err(JsError("generator is already running".into()));
            }
            record.complete_taking()
        };
        let cleanup = continuation
            .as_ref()
            .map(|continuation| self.close_suspended_iterators(p, continuation))
            .unwrap_or(Ok(()));
        cleanup?;
        let result = self.iterator_result(value, true)?;
        Ok(result)
    }

    pub(super) fn complete_generator_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let Some(record) = self.generator_record_mut(generator) else {
            return Err(JsError("generator receiver is invalid".into()));
        };
        if record.is_executing() {
            return Err(JsError("generator is already running".into()));
        }
        if record.is_completed() {
            return self.iterator_result(value, true);
        }
        if self.prepare_generator_return(generator, value)? {
            return self.resume_generator(p, generator, &[], None);
        }
        let continuation = self
            .generator_record_mut(generator)
            .and_then(|record| record.continuation())
            .cloned();
        let cleanup = continuation
            .as_ref()
            .map(|continuation| self.close_suspended_iterators(p, continuation))
            .unwrap_or(Ok(()));
        self.close_generator(generator)?;
        cleanup?;
        self.iterator_result(value, true)
    }

    /// The handler a return unwinds to from the suspended generator `generator`: its return target, the
    /// slot the return value goes to, whether that slot is captured, and the environment. `None` when the
    /// generator has not started or no handler covers its suspension.
    fn return_unwind(&self, generator: Value) -> Result<Option<(u32, u16, bool, Value)>, JsError> {
        let unwind = {
            let Some(record) = (match self.core.heap.iterator(generator) {
                Some(IteratorRecord { ext, .. }) => ext.generator.as_ref(),
                _ => None,
            }) else {
                return Err(JsError("generator receiver is invalid".into()));
            };
            let Some(continuation) = record.continuation() else {
                return Err(JsError("generator is suspended".into()));
            };
            if matches!(continuation.completion, Completion::GeneratorStart) {
                return Ok(None);
            }
            let program = self
                .programs
                .get(continuation.frame.program)
                .ok_or_else(|| JsError("generator continuation program is unavailable".into()))?;
            let Some(function) = program.function_get(continuation.frame.function as usize) else {
                return Err(JsError("generator function is invalid".into()));
            };
            let suspended_instruction = continuation.frame.pc.saturating_sub(1) as u32;
            innermost_return_handler(
                function,
                suspended_instruction,
                continuation.frame.captured,
                continuation.frame.env,
            )
        };
        Ok(unwind)
    }

    pub(super) fn prepare_generator_return(
        &mut self,
        generator: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        let Some((target, slot, captured, env)) = self.return_unwind(generator)? else {
            return Ok(false);
        };
        self.store_return_value_slot(generator, captured, env, slot, value)?;
        self.resume_at_return_target(generator, target, value);
        Ok(true)
    }

    /// Writes the return value into the handler's `slot`: the environment `env` when the frame's locals
    /// are captured, else the suspended frame's locals.
    fn store_return_value_slot(
        &mut self,
        generator: Value,
        captured: bool,
        env: Value,
        slot: u16,
        value: Value,
    ) -> Result<(), JsError> {
        if captured {
            let Some(target_slot) = self.core.heap.environment_slot_mut(env, usize::from(slot))
            else {
                return Err(JsError("generator return slot is out of bounds".into()));
            };
            *target_slot = value;
        } else {
            let Some(record) = self.generator_record_mut(generator) else {
                return Err(JsError("generator receiver is invalid".into()));
            };
            let Some(continuation) = record.continuation_mut() else {
                return Err(JsError("generator is suspended".into()));
            };
            let Some(target_slot) = continuation.frame.locals.get_mut(usize::from(slot)) else {
                return Err(JsError("generator return slot is out of bounds".into()));
            };
            *target_slot = value;
        }
        Ok(())
    }

    /// Resumes the suspended generator at the handler's `target` with the return completion `value`.
    fn resume_at_return_target(&mut self, generator: Value, target: u32, value: Value) {
        if let Some(continuation) = self
            .generator_record_mut(generator)
            .and_then(|record| record.continuation_mut())
        {
            continuation.frame.pc = target as usize;
            continuation.resume_register = None;
            continuation.completion = Completion::Return(value);
        }
    }
}
