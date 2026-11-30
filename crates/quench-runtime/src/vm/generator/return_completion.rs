//! Generator and async generator: return completion.

use super::*;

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
            return Ok(promise);
        }
        if kind == IteratorKind::Generator
            && let Some((iterator, _)) = self.yield_star_iterator(generator)
        {
            return self.return_from_yield_star(p, generator, iterator, value);
        }
        if kind == IteratorKind::Generator {
            return self.complete_generator_return(p, generator, value);
        }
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

    pub(super) fn prepare_generator_return(
        &mut self,
        generator: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        let unwind = {
            let Some(record) = (match self.heap.iterator(generator) {
                Some(IteratorRecord { ext, .. }) => ext.generator.as_ref(),
                _ => None,
            }) else {
                return Err(JsError("generator receiver is invalid".into()));
            };
            let Some(continuation) = record.continuation() else {
                return Err(JsError("generator is suspended".into()));
            };
            if matches!(continuation.completion, Completion::GeneratorStart) {
                return Ok(false);
            }
            let program = self
                .programs
                .get(continuation.frame.program)
                .ok_or_else(|| JsError("generator continuation program is unavailable".into()))?;
            let Some(function) = program.function_get(continuation.frame.function as usize) else {
                return Err(JsError("generator function is invalid".into()));
            };
            let suspended_instruction = continuation.frame.pc.saturating_sub(1) as u32;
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
                        continuation.frame.captured,
                        continuation.frame.env,
                        handler.end - handler.start,
                    ))
                })
                .min_by_key(|(_, _, _, _, width)| *width)
                .map(|(target, slot, captured, env, _)| (target, slot, captured, env))
        };
        let Some((target, slot, captured, env)) = unwind else {
            return Ok(false);
        };

        if captured {
            let Some(target_slot) = self.heap.environment_slot_mut(env, usize::from(slot)) else {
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
        if let Some(continuation) = self
            .generator_record_mut(generator)
            .and_then(|record| record.continuation_mut())
        {
            continuation.frame.pc = target as usize;
            continuation.resume_register = None;
            continuation.completion = Completion::Return(value);
        }
        Ok(true)
    }
}
