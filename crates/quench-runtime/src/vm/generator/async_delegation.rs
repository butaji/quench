//! Generator and async generator: async delegation.

use super::*;

/// The state array's slot of the delegate's `async_from_sync` flag (after the generator, the destination,
/// the throwing and adapter flags).
const ASYNC_FROM_SYNC_SLOT: usize = 4;

/// The operands of one delegation step (`async_delegate_operation`).
struct DelegateStep {
    generator: Value,
    iterator: Value,
    receiver: Value,
    atom: Atom,
    argument: Value,
    destination: u16,
    throwing: bool,
    adapter: bool,
    async_from_sync: bool,
}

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
        let (receiver, adapter) = match self.core.heap.iterator(iterator) {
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
        let operation = self.async_delegate_operation(
            p,
            DelegateStep {
                generator,
                iterator,
                receiver,
                atom,
                argument,
                destination,
                throwing,
                adapter,
                async_from_sync,
            },
        );
        match operation {
            Ok(promise) => Ok(promise),
            Err(error) => self.fail_async_delegate(p, generator, error, async_from_sync),
        }
    }

    /// One step of an async generator's delegation to `receiver` (the iterator's `atom` method, or its
    /// `return` on a missing `throw`): the promise the delegation's reactions settle.
    fn async_delegate_operation(
        &mut self,
        p: &ResidualProgram,
        step: DelegateStep,
    ) -> Result<Value, JsError> {
        let DelegateStep {
            generator,
            iterator,
            receiver,
            atom,
            argument,
            destination,
            throwing,
            adapter,
            async_from_sync,
        } = step;
        let method = self.get_property(p, receiver, atom)?;
        if method.is_undefined() || method.is_null() {
            return self.delegate_without_method(p, generator, receiver, argument, throwing);
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "delegated iterator method is not callable".into()));
        }
        let result = self.call_value(p, method, receiver, &[argument])?;
        let promise = self.delegation_promise(p, iterator, result, throwing, adapter)?;
        let env =
            self.alloc_delegate_state(generator, destination, throwing, false, async_from_sync);
        self.then_with_natives(
            p,
            promise,
            ASYNC_GENERATOR_DELEGATE_REACTIONS,
            env,
            ThenCapability::Species,
        )
    }

    /// The promise a delegation step's `result` settles. Async-from-sync iteration awaits both
    /// the synchronous iterator result and its `value` before async-generator delegation sees it,
    /// with the same adapter operation as ordinary `for await` steps.
    fn delegation_promise(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        result: Value,
        throwing: bool,
        adapter: bool,
    ) -> Result<Value, JsError> {
        let result = if adapter {
            self.async_from_sync_result(p, iterator, result, throwing)?
        } else {
            result
        };
        self.promise_for_value(p, result)
    }

    /// A delegation whose iterator has no method of the operation's name: a `return` completes the
    /// generator with the argument, and a missing `throw` closes the iterator and throws.
    fn delegate_without_method(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        receiver: Value,
        argument: Value,
        throwing: bool,
    ) -> Result<Value, JsError> {
        if throwing {
            let return_atom = self.intern_atom("return");
            let return_method = self.get_property(p, receiver, return_atom)?;
            if !return_method.is_undefined() && !return_method.is_null() {
                if !self.is_function(return_method) {
                    return Err(self.type_error(p, "iterator return method is not callable".into()));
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

    /// A delegated value of an async-from-sync iterator (`adapter` set): the settled value of its
    /// promise, or the rejection it carries. Any other value passes unchanged.
    fn async_from_sync_settled_value(
        &mut self,
        p: &ResidualProgram,
        adapter: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        if self.truthy(adapter) {
            let resolved = self.promise_for_value(p, value)?;
            let state = self
                .promise_record(resolved)
                .cloned()
                .ok_or_else(|| JsError("async-from-sync value lost its Promise".into()))?;
            Ok(match state.state() {
                PromiseState::Fulfilled => state.result(),
                PromiseState::Rejected => {
                    return Err(JsError::thrown(
                        state.result(),
                        "async-from-sync value rejected".into(),
                    ));
                }
                PromiseState::Pending => value,
            })
        } else {
            Ok(value)
        }
    }

    /// A delegation whose iterator reported done with `value`: a throwing delegation resumes the
    /// generator with it, any other completes the generator's `return` with it.
    fn finish_async_delegate(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        destination: Value,
        throwing: Value,
        value: Value,
    ) -> Result<Value, JsError> {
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

    /// The state array a delegation's reactions read: the generator, the destination, the throwing and
    /// adapter flags, and whether the iterator is async-from-sync.
    fn alloc_delegate_state(
        &mut self,
        generator: Value,
        destination: u16,
        throwing: bool,
        adapter: bool,
        async_from_sync: bool,
    ) -> Value {
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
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
        ))
    }

    /// A failed delegation step: an async-from-sync delegate's failure settles the request's promise
    /// rejected, any other rejects through the generator.
    fn fail_async_delegate(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        error: JsError,
        async_from_sync: bool,
    ) -> Result<Value, JsError> {
        if async_from_sync {
            if let Some(record) = self.generator_record_mut(generator) {
                record.complete();
            }
            let reason = error
                .thrown_value()
                .unwrap_or_else(|| self.core.heap.alloc(Cell::Error(error.into_message())));
            let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
            self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
            Ok(promise)
        } else {
            self.resume_async_generator_with_throw(p, generator, error)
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
        let Some(elements) = self.core.heap.array_elements(env) else {
            return Err(JsError("async delegate reaction state is invalid".into()));
        };
        let held_values = elements.as_slice();
        let [generator, destination, throwing, adapter, _async_from_sync] = &*held_values else {
            return Err(JsError("async delegate reaction state is malformed".into()));
        };
        let (generator, destination, throwing, adapter) =
            (*generator, *destination, *throwing, *adapter);
        if !self.is_object_like(result) {
            let error = self.type_error(p, "iterator result is not an object".into());
            return self.resume_async_generator_with_throw(p, generator, error);
        }
        let done_atom = self.atom_state.runtime_atoms.done;
        let done_value = match self.get_property(p, result, done_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_async_generator_with_throw(p, generator, error),
        };
        let done = self.truthy(done_value);
        let value_atom = self.atom_state.runtime_atoms.value;
        let value = match self.get_property(p, result, value_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_async_generator_with_throw(p, generator, error),
        };
        let value = self.async_from_sync_settled_value(p, adapter, value)?;
        if !done {
            return self.iterator_result(value, false);
        }
        self.finish_async_delegate(p, generator, destination, throwing, value)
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
        let Some(elements) = self.core.heap.array_elements(env) else {
            return Err(JsError("async delegate rejection state is invalid".into()));
        };
        let generator = elements
            .first()
            .ok_or_else(|| JsError("async delegate rejection state is malformed".into()))?;
        let async_from_sync = elements
            .get(ASYNC_FROM_SYNC_SLOT)
            .is_some_and(|value| self.truthy(value));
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
