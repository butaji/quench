//! Generator and async generator: async request queue.

use super::*;

impl Vm {
    pub(in crate::vm) fn async_generator_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !matches!(
            self.heap.iterator(receiver),
            Some(IteratorRecord {
                kind: IteratorKind::AsyncGenerator,
                ext,
                ..
            }) if ext.generator.is_some()
        ) {
            let name = match native {
                Native::AsyncGeneratorNext => "next",
                Native::AsyncGeneratorReturn => "return",
                Native::AsyncGeneratorThrow => "throw",
                _ => unreachable!(),
            };
            let error = self.type_error(
                p,
                format!("AsyncGenerator.{name} called on incompatible receiver"),
            );
            let reason = error
                .thrown_value()
                .unwrap_or_else(|| self.heap.alloc(Cell::Error(error.into_message())));
            let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
            self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
            return Ok(promise);
        }
        match native {
            Native::AsyncGeneratorNext => self.async_generator_next(p, receiver, args),
            Native::AsyncGeneratorReturn => self.generator_return(p, receiver, args),
            Native::AsyncGeneratorThrow => self.generator_throw(p, receiver, args),
            _ => Err(JsError("invalid async generator method".into())),
        }
    }

    pub(super) fn resume_async_generator_with_throw(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        error: JsError,
    ) -> Result<Value, JsError> {
        let reason = error
            .thrown_value()
            .unwrap_or_else(|| self.heap.alloc(Cell::Error(error.into_message())));
        let continuation = match self.generator_record_mut(generator) {
            Some(record) => record.resume(),
            None => None,
        };
        let Some(mut continuation) = continuation else {
            let promise = self.with_call_roots([reason], |vm| vm.promise_object())?;
            self.promise_settle(p, promise, PromiseState::Rejected, reason)?;
            return Ok(promise);
        };
        continuation.frame.pc += 1;
        continuation.resume_register = None;
        let (rejected, promise) = self.with_gathered_call_roots(
            |out| {
                continuation.extend_roots(out);
                out.extend([generator, reason]);
            },
            |vm| {
                let rejected = vm.promise_object()?;
                vm.with_call_roots([rejected], |vm| {
                    vm.promise_settle(p, rejected, PromiseState::Rejected, reason)?;
                    let promise = vm.promise_object()?;
                    Ok((rejected, promise))
                })
            },
        )?;
        self.async_generator_await(p, generator, promise, continuation, rejected)?;
        Ok(promise)
    }

    pub(in crate::vm) fn async_generator_next(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.async_generator_next_with_promise(p, generator, value, promise, None)?;
        self.resume_async_generator_queue(p, generator)?;
        Ok(promise)
    }

    pub(in crate::vm) fn resume_async_generator_queue(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
    ) -> Result<(), JsError> {
        loop {
            let request = match self.generator_record_mut(generator) {
                Some(record) if !record.is_executing() => record.next_request(),
                _ => None,
            };
            let Some(request) = request else {
                return Ok(());
            };
            match request.operation {
                AsyncGeneratorOperation::Next => {
                    self.async_generator_next_with_promise(
                        p,
                        generator,
                        request.value,
                        request.promise,
                        None,
                    )?;
                }
                AsyncGeneratorOperation::Return => {
                    self.async_generator_return_ready(
                        p,
                        generator,
                        request.value,
                        request.promise,
                    )?;
                }
                AsyncGeneratorOperation::Throw => {
                    self.async_generator_throw_ready(p, generator, request.value, request.promise)?;
                }
            }
            // A request that left the generator executing ends the loop at the next pop.
        }
    }

    pub(super) fn async_generator_throw_ready(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
        promise: Value,
    ) -> Result<(), JsError> {
        let Some(record) = self.generator_record_mut(generator) else {
            return Err(JsError("async generator receiver is invalid".into()));
        };
        if record.is_completed() {
            return self.promise_settle(p, promise, PromiseState::Rejected, value);
        }
        if record.is_executing() {
            record.requests.push_back(AsyncGeneratorRequest {
                operation: AsyncGeneratorOperation::Throw,
                promise,
                value,
            });
            return Ok(());
        }
        if let Some((iterator, destination)) = self.yield_star_iterator(generator) {
            let completion =
                self.async_generator_delegate(p, generator, iterator, destination, value, true)?;
            return self.forward_promise(p, completion, promise);
        }
        self.async_generator_next_with_promise(
            p,
            generator,
            Value::UNDEFINED,
            promise,
            Some(JsError::thrown(value, "async generator throw".into())),
        )?;
        Ok(())
    }

    /// The request `promise` of an async generator resumes it with `value`, or with
    /// `initial_error` thrown where it suspended: its frame stays in its record, which runs it
    /// (`Vm::resume_request`). A request of a running generator queues, and of a completed one
    /// is answered at once.
    pub(super) fn async_generator_next_with_promise(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
        promise: Value,
        initial_error: Option<JsError>,
    ) -> Result<Value, JsError> {
        self.with_call_roots([generator, value, promise], |vm| {
            let Some((starting, program, realm)) =
                vm.async_request_target(p, generator, value, promise)?
            else {
                return Ok(promise);
            };
            vm.resume_async_next(
                p,
                generator,
                promise,
                value,
                initial_error,
                starting,
                program,
                realm,
            )
        })
    }

    /// The resumption point of the suspended continuation for a request. A request of a running
    /// generator is queued and one of a completed generator is answered at once: both give `None`.
    fn async_request_target(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
        promise: Value,
    ) -> Result<Option<(bool, ProgramId, Value)>, JsError> {
        let Some(record) = self.generator_record_mut(generator) else {
            return Err(JsError("async generator receiver is invalid".into()));
        };
        if record.is_executing() {
            record.requests.push_back(AsyncGeneratorRequest {
                operation: AsyncGeneratorOperation::Next,
                promise,
                value,
            });
            return Ok(None);
        }
        if record.is_completed() {
            self.resolve_iterator_result(p, promise, Value::UNDEFINED, true)?;
            return Ok(None);
        }
        let Some(continuation) = record.suspended_continuation() else {
            return Err(JsError("async generator is suspended".into()));
        };
        Ok(Some((
            matches!(continuation.completion, Resumption::GeneratorStart),
            continuation.program(),
            record.realm,
        )))
    }

    /// Resumes the async generator `generator` for the request `promise` with `value` (or with
    /// `initial_error`): a generator that has not started closes without running, else its frame runs.
    fn resume_async_next(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        value: Value,
        initial_error: Option<JsError>,
        starting: bool,
        program: ProgramId,
        realm: Value,
    ) -> Result<Value, JsError> {
        // A generator that has not started closes without running its body.
        if starting && let Some(error) = initial_error {
            self.fail_async_generator(p, generator, promise, error)?;
            return Ok(promise);
        }
        if self.programs.get(program).is_none() {
            let error = JsError("async generator continuation program is unavailable".into());
            self.fail_async_generator(p, generator, promise, error)?;
            return Ok(promise);
        }
        let how = match initial_error {
            Some(error) => JobResume::Throws(error),
            None => JobResume::Sends(value),
        };
        let previous_global = self.switch_realm_global(realm);
        let resumed = self.resume_request(p, generator, promise, how);
        self.switch_realm_global(previous_global);
        resumed?;
        Ok(promise)
    }

    /// An async generator whose activation awaits `value` inside its body, or is resumed with a
    /// rejection through an await: its frame parks in the record, busy, and the reaction
    /// holds the generator (`AwaitKind::generator_await`).
    pub(in crate::vm) fn async_generator_await(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        continuation: Continuation,
        value: Value,
    ) -> Result<(), JsError> {
        if let Some(record) = self.generator_record_mut(generator) {
            record.await_with(continuation);
        }
        self.enqueue_async_resume(p, AwaitKind::generator_await(generator), promise, value)
    }

    pub(in crate::vm) fn async_generator_yield(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        frame: Box<Frame>,
        value: Value,
        destination: u16,
        delegated: bool,
    ) -> Result<(), JsError> {
        let continuation = self.suspend_activation(
            frame,
            Resumption::Yield(value),
            Some(destination),
            Value::UNDEFINED,
        );
        if let Some(record) = self.generator_record_mut(generator) {
            if delegated {
                record.suspend(continuation);
            } else {
                record.await_with(continuation);
            }
        }
        if delegated {
            self.resolve_iterator_result(p, promise, value, false)?;
            return Ok(());
        }
        // The yield awaits its value first; its continuation stays in the record.
        self.enqueue_async_resume(
            p,
            AwaitKind::AsyncGeneratorYield { generator },
            promise,
            value,
        )
    }

    pub(in crate::vm) fn finish_async_generator(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        value: Value,
    ) -> Result<(), JsError> {
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
        self.resolve_iterator_result(p, promise, value, true)
    }

    pub(in crate::vm) fn fail_async_generator(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        promise: Value,
        error: JsError,
    ) -> Result<(), JsError> {
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
        let reason = error
            .thrown_value()
            .unwrap_or_else(|| self.heap.alloc(Cell::Error(error.into_message())));
        self.promise_settle(p, promise, PromiseState::Rejected, reason)
    }
}
