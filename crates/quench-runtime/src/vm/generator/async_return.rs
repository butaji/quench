//! Generator and async generator: async return.

use super::*;

impl Vm {
    pub(super) fn async_generator_return_ready(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
        promise: Value,
    ) -> Result<(), JsError> {
        self.with_call_roots([generator, value, promise], |vm| {
            if let Some((iterator, destination)) = vm.yield_star_iterator(generator) {
                let awaited = match vm.promise_for_value(p, value) {
                    Ok(promise) => promise,
                    Err(error) => {
                        let reason = error.thrown_value().unwrap_or_else(|| {
                            vm.core.heap.alloc(Cell::Error(error.into_message()))
                        });
                        vm.promise_settle(p, promise, PromiseState::Rejected, reason)?;
                        return Ok(());
                    }
                };
                let environment = vm.core.heap.alloc_array(crate::heap::ArrayObject::new(
                    Self::empty_object(vm.prototypes.array_proto),
                    vec![generator, iterator, Value::number(f64::from(destination))],
                ));
                let start =
                    vm.native_with_env(Native::AsyncGeneratorDelegateReturnStart, environment);
                let completion = vm.promise_then(p, awaited, start, Value::UNDEFINED)?;
                vm.forward_promise(p, completion, promise)?;
                return Ok(());
            }
            vm.await_async_generator_return(p, generator, value, promise)
        })
    }

    // Direct and delegated returns share awaited completion and the compiled
    // finally/loop cleanup of their original generator frame.
    pub(super) fn await_async_generator_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
        promise: Value,
    ) -> Result<(), JsError> {
        self.with_call_roots([generator, value, promise], |vm| {
            if let Some(record) = vm.generator_record_mut(generator) {
                record.await_return();
            }
            let awaited = match vm.promise_for_value(p, value) {
                Ok(promise) => promise,
                Err(error) => {
                    let reason = error
                        .thrown_value()
                        .unwrap_or_else(|| vm.core.heap.alloc(Cell::Error(error.into_message())));
                    if let Some(record) = vm.generator_record_mut(generator) {
                        record.stop();
                    }
                    vm.async_generator_throw_ready(p, generator, reason, promise)?;
                    vm.resume_async_generator_queue(p, generator)?;
                    return Ok(());
                }
            };
            let environment = vm.core.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(vm.prototypes.array_proto),
                vec![generator, promise],
            ));
            let natives = [
                Native::AsyncGeneratorReturnFulfilled,
                Native::AsyncGeneratorReturnRejected,
            ];
            vm.then_with_natives(p, awaited, natives, environment, ThenCapability::Resolving)?;
            Ok(())
        })
    }

    pub(in crate::vm) fn async_generator_return_fulfilled(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError("async generator return reaction without state".into()))?;
        let Some(elements) = self.core.heap.array_elements(environment) else {
            return Err(JsError("async generator return state is invalid".into()));
        };
        let held_values = elements.as_slice();
        let [generator, promise] = &*held_values else {
            return Err(JsError("async generator return state is malformed".into()));
        };
        let (generator, promise) = (*generator, *promise);
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let resume_body = self.stop_for_return(generator)?;
        if resume_body && self.prepare_generator_return(generator, value)? {
            self.async_generator_next_with_promise(p, generator, Value::UNDEFINED, promise, None)?;
            self.resume_async_generator_queue(p, generator)?;
            return Ok(Value::UNDEFINED);
        }
        if self.close_return_iterators(p, generator, promise, resume_body)? {
            return Ok(Value::UNDEFINED);
        }
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
        let result = self.iterator_result(value, true)?;
        self.promise_settle(p, promise, PromiseState::Fulfilled, result)?;
        self.resume_async_generator_queue(p, generator)?;
        Ok(Value::UNDEFINED)
    }

    /// Stops the generator for a return request and reports whether its body must resume (it has a
    /// suspended continuation that has started).
    fn stop_for_return(&mut self, generator: Value) -> Result<bool, JsError> {
        let record = self
            .generator_record_mut(generator)
            .ok_or_else(|| JsError("async generator receiver is invalid".into()))?;
        record.stop();
        Ok(record.continuation().is_some_and(|continuation| {
            !matches!(continuation.completion, Completion::GeneratorStart)
        }))
    }

    /// Closes the iterators a suspended body holds before it completes for a return. `Ok(true)` when
    /// closing failed: the request is then rejected and the queue resumed, and the caller stops.
    fn close_return_iterators(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        resume_body: bool,
    ) -> Result<bool, JsError> {
        let continuation = self
            .generator_record_mut(generator)
            .and_then(|record| record.take_suspended());
        if resume_body && let Some(continuation) = continuation {
            let cleanup = self.close_suspended_iterators(p, &continuation);
            if let Err(error) = cleanup {
                self.fail_async_generator(p, generator, promise, error)?;
                self.resume_async_generator_queue(p, generator)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(in crate::vm) fn async_generator_return_rejected(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError("async generator return rejection without state".into()))?;
        let Some(elements) = self.core.heap.array_elements(environment) else {
            return Err(JsError("async generator return state is invalid".into()));
        };
        let held_values = elements.as_slice();
        let [generator, promise] = &*held_values else {
            return Err(JsError("async generator return state is malformed".into()));
        };
        let (generator, promise) = (*generator, *promise);
        if let Some(record) = self.generator_record_mut(generator) {
            record.stop();
        }
        self.async_generator_throw_ready(
            p,
            generator,
            args.first().copied().unwrap_or(Value::UNDEFINED),
            promise,
        )?;
        self.resume_async_generator_queue(p, generator)?;
        Ok(Value::UNDEFINED)
    }

    pub(in crate::vm) fn async_generator_delegate_return_start(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError("async delegate return without state".into()))?;
        let Some(elements) = self.core.heap.array_elements(environment) else {
            return Err(JsError("async delegate return state is invalid".into()));
        };
        let held_values = elements.as_slice();
        let [generator, iterator, destination] = &*held_values else {
            return Err(JsError("async delegate return state is malformed".into()));
        };
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        if let Some(IteratorRecord {
            source,
            kind: IteratorKind::AsyncFromSync,
            ..
        }) = self.core.heap.iterator(*iterator)
        {
            return self.return_from_async_from_sync(
                p,
                *generator,
                *iterator,
                *source,
                destination.as_number().unwrap_or(0.0) as u16,
                value,
            );
        }
        self.async_generator_delegate(
            p,
            *generator,
            *iterator,
            destination.as_number().unwrap_or(0.0) as u16,
            value,
            false,
        )
    }
}
