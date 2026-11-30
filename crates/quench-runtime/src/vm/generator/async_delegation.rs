//! Generator and async generator: async delegation.

use super::*;

/// The state array's slot of the delegate's `async_from_sync` flag (after the generator, the destination,
/// the throwing and adapter flags).
const ASYNC_FROM_SYNC_SLOT: usize = 4;

impl Vm {
    pub(super) fn async_generator_delegate(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        iterator: Value,
        destination: u16,
        argument: Value,
        throwing: bool,
    ) -> Result<Value, JsError> {
        let (receiver, adapter) = match self.heap.iterator(iterator) {
            Some(IteratorRecord {
                source,
                kind: IteratorKind::AsyncFromSync,
                ..
            }) => (*source, true),
            _ => (iterator, false),
        };
        let async_from_sync = adapter;
        let name = if throwing { "throw" } else { "return" };
        let atom = self.intern_atom(name);
        let operation = (|| {
            let method = self.get_property(p, receiver, atom)?;
            if method.is_undefined() || method.is_null() {
                if throwing {
                    let return_atom = self.intern_atom("return");
                    let return_method = self.get_property(p, receiver, return_atom)?;
                    if !return_method.is_undefined() && !return_method.is_null() {
                        if !self.is_function(return_method) {
                            return Err(
                                self.type_error(p, "iterator return method is not callable".into())
                            );
                        }
                        let _ = self.call_value(p, return_method, receiver, &[])?;
                    }
                    if let Some(record) = self.generator_record_mut(generator) {
                        record.complete();
                    }
                    return Err(self.type_error(p, "delegated iterator has no throw method".into()));
                }
                let promise = self.promise_object()?;
                self.await_async_generator_return(p, generator, argument, promise)?;
                return Ok(promise);
            }
            if !self.is_function(method) {
                return Err(self.type_error(p, "delegated iterator method is not callable".into()));
            }
            let result = self.call_value(p, method, receiver, &[argument])?;
            // Async-from-sync iteration awaits both the synchronous iterator
            // result and its `value` before async-generator delegation sees it.
            // Reuse the same adapter operation as ordinary `for await` steps.
            let (result, adapter) = if adapter {
                (
                    self.async_from_sync_result(p, iterator, result, throwing)?,
                    false,
                )
            } else {
                (result, false)
            };
            let promise = self.promise_for_value(p, result)?;
            let env = self.heap.alloc_array(crate::heap::ArrayObject::new(
                    Self::empty_object(self.array_proto),
                    vec![
                        generator,
                        Value::number(f64::from(destination)),
                        Value::number(if throwing { 1.0 } else { 0.0 }),
                        Value::number(if adapter { 1.0 } else { 0.0 }),
                        if async_from_sync {
                            Value::TRUE
                        } else {
                            Value::FALSE
                        },
                    ],
                ));
            self.then_with_natives(p, promise, ASYNC_GENERATOR_DELEGATE_REACTIONS, env, ThenCapability::Species)
        })();
        match operation {
            Ok(promise) => Ok(promise),
            Err(error) => {
                if async_from_sync {
                    if let Some(record) = self.generator_record_mut(generator) {
                        record.complete();
                    }
                    let reason = error
                        .thrown_value()
                        .unwrap_or_else(|| self.heap.alloc(Cell::Error(error.into_message())));
                    let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
                    self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
                    Ok(promise)
                } else {
                    self.resume_async_generator_with_throw(p, generator, error)
                }
            }
        }
    }

    pub(in crate::vm) fn async_generator_delegate_fulfilled(
        &mut self,
        p: &ResidualProgram,
        _this: Value,
        result: Value,
    ) -> Result<Value, JsError> {
        let env = self
            .active_native_env()
            .ok_or_else(|| JsError("async delegate reaction without state".into()))?;
        let Some(elements) = self.heap.array_elements(env) else {
            return Err(JsError("async delegate reaction state is invalid".into()));
        };
        let held_values = elements.as_slice();
        let [generator, destination, throwing, adapter, _async_from_sync] = &*held_values
        else {
            return Err(JsError("async delegate reaction state is malformed".into()));
        };
        let (generator, destination, throwing, adapter) =
            (*generator, *destination, *throwing, *adapter);
        if !self.is_object_like(result) {
            let error = self.type_error(p, "iterator result is not an object".into());
            return self.resume_async_generator_with_throw(p, generator, error);
        }
        let done_atom = self.runtime_atoms.done;
        let done_value = match self.get_property(p, result, done_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_async_generator_with_throw(p, generator, error),
        };
        let done = self.truthy(done_value);
        let value_atom = self.runtime_atoms.value;
        let value = match self.get_property(p, result, value_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_async_generator_with_throw(p, generator, error),
        };
        let value = if self.truthy(adapter) {
            let resolved = self.promise_for_value(p, value)?;
            let state = self
                .promise_record(resolved)
                .cloned()
                .ok_or_else(|| JsError("async-from-sync value lost its Promise".into()))?;
            match state.state() {
                PromiseState::Fulfilled => state.result(),
                PromiseState::Rejected => {
                    return Err(JsError::thrown(
                        state.result(),
                        "async-from-sync value rejected".into(),
                    ));
                }
                PromiseState::Pending => value,
            }
        } else {
            value
        };
        if !done {
            return self.iterator_result(value, false);
        }
        if self.truthy(throwing) {
            if let Some(record) = self.generator_record_mut(generator)
                && let Some(continuation) = record.continuation_mut()
            {
                continuation.frame.pc += 1;
                continuation.resume_register = None;
                if let Some(slot) = continuation
                    .frame
                    .registers
                    .get_mut(destination.as_number().unwrap_or(0.0) as usize)
                {
                    *slot = value;
                }
            }
            self.async_generator_next(p, generator, &[])
        } else {
            let promise = self.promise_object()?;
            self.await_async_generator_return(p, generator, value, promise)?;
            Ok(promise)
        }
    }

    pub(in crate::vm) fn async_generator_delegate_rejected(
        &mut self,
        p: &ResidualProgram,
        _this: Value,
        reason: Value,
    ) -> Result<Value, JsError> {
        let env = self
            .active_native_env()
            .ok_or_else(|| JsError("async delegate rejection without state".into()))?;
        let Some(elements) = self.heap.array_elements(env) else {
            return Err(JsError("async delegate rejection state is invalid".into()));
        };
        let generator = elements
            .first()
            
            .ok_or_else(|| JsError("async delegate rejection state is malformed".into()))?;
        let async_from_sync = elements.get(ASYNC_FROM_SYNC_SLOT).is_some_and(|value| self.truthy(value));
        let error = JsError::thrown(reason, "delegated async iterator rejected".into());
        if async_from_sync {
            self.fail_async_generator_delegate(generator, error)
        } else {
            self.resume_async_generator_with_throw(p, generator, error)
        }
    }

    pub(super) fn fail_async_generator_delegate(
        &mut self,
        generator: Value,
        error: JsError,
    ) -> Result<Value, JsError> {
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
        Err(error)
    }
}
