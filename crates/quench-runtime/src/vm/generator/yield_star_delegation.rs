//! Generator and async generator: yield star delegation.

use super::*;

impl Vm {
    pub(super) fn forward_promise(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        target: Value,
    ) -> Result<(), JsError> {
        if !self.is_promise(source) {
            return Err(JsError(
                "async generator request result is not a Promise".into(),
            ));
        }
        self.attach_promise_reaction(p, source, Value::UNDEFINED, Value::UNDEFINED, target)
    }

    // HAND-WRITTEN [is is_yield_star]
    // Why: decodes the suspended generator's instruction by hand to find the yield star iterator and its register.
    // Delete by: the continuation should carry its delegated iterator as an edge fact minted at suspend, not be re-decoded here.
    pub(in crate::vm) fn yield_star_iterator(&self, generator: Value) -> Option<(Value, u16)> {
        let record = match self.core.heap.iterator(generator) {
            Some(IteratorRecord { ext, .. }) => ext.generator.as_ref()?,
            _ => return None,
        };
        let continuation = record.continuation()?;
        let program = self
            .program_state
            .programs
            .get(continuation.frame.program)?;
        let function = program.function_get(continuation.frame.function as usize)?;
        let instruction = *function.code.get(continuation.frame.pc)?;
        let instruction = if instruction.is_wide() {
            function.wide.get(instruction.wide_index()).copied()?
        } else {
            instruction.as_wide()
        };
        if !instruction.op().is_yield_star() {
            return None;
        }
        let iterator = *continuation
            .frame
            .registers
            .get(usize::from(instruction.register_c()))?;
        (!iterator.is_undefined()).then_some((iterator, instruction.result_register()))
    }

    pub(super) fn return_from_yield_star(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        iterator: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let atom = self.intern_atom("return");
        let method = match self.get_property(p, iterator, atom) {
            Ok(method) => method,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if method.is_undefined() || method.is_null() {
            return self.complete_generator_return(p, generator, value);
        }
        if !self.is_function(method) {
            let error = self.type_error(p, "iterator return method is not callable".into());
            return self.resume_generator(p, generator, &[], Some(error));
        }
        let result = match self.call_value(p, method, iterator, &[value]) {
            Ok(result) => result,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if !self.is_object_like(result) {
            let error = self.type_error(p, "iterator return result is not an object".into());
            return self.resume_generator(p, generator, &[], Some(error));
        }
        self.finish_yield_star_return(p, generator, result)
    }

    pub(super) fn return_from_async_from_sync(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        adapter: Value,
        iterator: Value,
        destination: u16,
        value: Value,
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let atom = self.intern_atom("return");
        let method = match self.get_property(p, iterator, atom) {
            Ok(method) => method,
            Err(error) => {
                return self.fail_return_delegate(p, generator, promise, error);
            }
        };
        if method.is_undefined() || method.is_null() {
            self.await_async_generator_return(p, generator, value, promise)?;
            return Ok(promise);
        }
        if !self.is_function(method) {
            let error = self.type_error(p, "iterator return method is not callable".into());
            return self.fail_return_delegate(p, generator, promise, error);
        }
        let result = match self.call_value(p, method, iterator, &[value]) {
            Ok(result) => result,
            Err(error) => {
                return self.fail_return_delegate(p, generator, promise, error);
            }
        };
        if !self.is_object_like(result) {
            let error = self.type_error(p, "iterator return result is not an object".into());
            return self.fail_return_delegate(p, generator, promise, error);
        }
        let unwrapped = self.async_from_sync_result(p, adapter, result, false)?;
        self.then_return_reaction(p, generator, destination, unwrapped)
    }

    /// Fails an async-from-sync `return` delegate's request `promise` with `error`.
    fn fail_return_delegate(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        error: JsError,
    ) -> Result<Value, JsError> {
        self.fail_async_generator(p, generator, promise, error)?;
        Ok(promise)
    }

    /// Settles an async-from-sync `return` delegate's `unwrapped` promise through the generator's return
    /// reactions, which resume the generator with `destination` and the value.
    fn then_return_reaction(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        destination: u16,
        unwrapped: Value,
    ) -> Result<Value, JsError> {
        let env = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            vec![
                generator,
                Value::number(f64::from(destination)),
                Value::FALSE,
                Value::FALSE,
                Value::TRUE,
            ],
        ));
        self.then_with_natives(
            p,
            unwrapped,
            ASYNC_GENERATOR_DELEGATE_REACTIONS,
            env,
            ThenCapability::Species,
        )
    }

    /// A delegate's `return` that produced `result`: the generator completes with its `value` once it is
    /// done, and the `yield*` yields the result otherwise.
    fn finish_yield_star_return(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        result: Value,
    ) -> Result<Value, JsError> {
        let done_atom = self.atom_state.runtime_atoms.done;
        let done = match self.get_property(p, result, done_atom) {
            Ok(done) => done,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if !self.truthy(done) {
            return Ok(result);
        }
        let value_atom = self.atom_state.runtime_atoms.value;
        let value = match self.get_property(p, result, value_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        self.complete_generator_return(p, generator, value)
    }

    pub(super) fn close_suspended_iterators(
        &mut self,
        p: &ResidualProgram,
        continuation: &Continuation,
    ) -> Result<(), JsError> {
        self.with_call_roots(continuation.roots(), |vm| {
            let mut first_error = None;
            for cleanup in continuation.frame.active_iterators.iter().rev() {
                let Some(&done) = continuation.frame.registers.get(usize::from(cleanup.done))
                else {
                    first_error
                        .get_or_insert_with(|| JsError("invalid iterator cleanup state".into()));
                    continue;
                };
                if vm.truthy(done) {
                    continue;
                }
                let Some(&iterator) = continuation
                    .frame
                    .registers
                    .get(usize::from(cleanup.iterator))
                else {
                    first_error
                        .get_or_insert_with(|| JsError("invalid iterator cleanup target".into()));
                    continue;
                };
                if let Err(error) = vm.iterator_close(p, iterator) {
                    first_error.get_or_insert(error);
                }
            }
            first_error.map_or(Ok(()), Err)
        })
    }

    pub(super) fn throw_into_yield_star(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        iterator: Value,
        destination: u16,
        value: Value,
    ) -> Result<Value, JsError> {
        let throw_atom = self.intern_atom("throw");
        let method = match self.get_property(p, iterator, throw_atom) {
            Ok(method) => method,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if method.is_undefined() || method.is_null() {
            return self.throw_into_outer_generator(p, generator, value);
        }
        if !self.is_function(method) {
            let error = self.type_error(p, "iterator throw method is not callable".into());
            return self.resume_generator(p, generator, &[], Some(error));
        }
        let result = match self.call_value(p, method, iterator, &[value]) {
            Ok(result) => result,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if !self.is_object_like(result) {
            let error = self.type_error(p, "iterator throw result is not an object".into());
            return self.resume_generator(p, generator, &[], Some(error));
        }
        let done_atom = self.atom_state.runtime_atoms.done;
        let done = match self.get_property(p, result, done_atom) {
            Ok(done) => self.truthy(done),
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if !done {
            return Ok(result);
        }
        self.complete_yield_star_throw(p, generator, destination, result)
    }

    /// A delegate's `throw` that reported done with `result`: the `yield*` completes with its `value`, and
    /// the generator resumes after the `yield*` with that value written to `destination`.
    fn complete_yield_star_throw(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        destination: u16,
        result: Value,
    ) -> Result<Value, JsError> {
        let value_atom = self.atom_state.runtime_atoms.value;
        let value = match self.get_property(p, result, value_atom) {
            Ok(value) => value,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        let epoch = self.core.heap.collection_epoch(); // after the reads, which may collect
        if let Some(record) = self.generator_record_mut(generator)
            && let Some(continuation) = record.continuation_mut()
        {
            continuation.frame.pc += 1;
            continuation.resume_register = None;
            // The written register need not be live at the suspension the mask describes.
            continuation.frame.settle_registers(epoch);
            if let Some(register) = continuation
                .frame
                .registers
                .get_mut(usize::from(destination))
            {
                *register = value;
            }
        }
        self.resume_generator(p, generator, &[], None)
    }

    pub(super) fn throw_into_outer_generator(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        _value: Value,
    ) -> Result<Value, JsError> {
        let return_atom = self.intern_atom("return");
        let iterator = self
            .yield_star_iterator(generator)
            .map(|(iterator, _)| iterator)
            .unwrap_or(Value::UNDEFINED);
        let method = match self.get_property(p, iterator, return_atom) {
            Ok(method) => method,
            Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
        };
        if !method.is_undefined() && !method.is_null() {
            if !self.is_function(method) {
                let error = self.type_error(p, "iterator return method is not callable".into());
                return self.resume_generator(p, generator, &[], Some(error));
            }
            let result = match self.call_value(p, method, iterator, &[]) {
                Ok(result) => result,
                Err(error) => return self.resume_generator(p, generator, &[], Some(error)),
            };
            if !self.is_object_like(result) {
                let error = self.type_error(p, "iterator return result is not an object".into());
                return self.resume_generator(p, generator, &[], Some(error));
            }
        }
        let error = self.type_error(p, "delegated iterator has no throw method".into());
        self.resume_generator(p, generator, &[], Some(error))
    }
}
