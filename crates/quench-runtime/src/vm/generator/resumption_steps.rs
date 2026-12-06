//! Generator and async generator: resumption steps.

use super::*;

#[path = "resumption_steps/creation.rs"]
mod creation;

impl Vm {
    /// The result of a generator step `resume`, whose activation became a frame (the lane's
    /// activations materialize from the record, `push_generator_window_frame`) and whose popped
    /// `frame` stopped at `stop` with `value`, as `resume_generator_step` finishes it: a
    /// yield keeps the frame as the generator's continuation and a return finishes the
    /// generator, each leaving the native activation; the step's iterator result, or the
    /// delegate's own result a `yield*` passes on.
    pub fn finish_materialized_generator_step(
        &mut self,
        frame: Box<Frame>,
        resume: GeneratorResume,
        value: Value,
        stop: MaterializedStop,
    ) -> Value {
        let generator = self
            .pop_host_frame()
            .expect("a resumed generator's activation");
        let done = match stop {
            MaterializedStop::Yielded {
                destination,
                delegated_result,
            } => {
                self.suspend_materialized_yield(generator, frame, destination, value);
                if let Some(result) = delegated_result {
                    return result;
                }
                false
            }
            MaterializedStop::Awaited { .. } => {
                unreachable!("only an async generator's frame awaits in place")
            }
            MaterializedStop::Returned => {
                self.finish_frame_scopes(&frame);
                self.pool_frame(frame);
                self.complete_generator(generator);
                true
            }
        };
        self.generator_step_result(value, done, resume.reuses_result)
    }

    /// Parks the frame of a materialized `yield` of `value` at `destination` as the continuation of
    /// `generator`, keeping the `with` scopes the frame holds above its base.
    fn suspend_materialized_yield(
        &mut self,
        generator: Value,
        mut frame: Box<Frame>,
        destination: crate::bytecode::Register,
        value: Value,
    ) {
        frame.with_objects = self.call_stack.with_stack.split_off(frame.with_base);
        if let Some(record) = self.generator_record_mut(generator) {
            record.suspend(Continuation::suspend(
                frame,
                Completion::Yield(value),
                Some(destination),
                Value::UNDEFINED,
            ));
        }
    }

    /// A generator step `resume` whose materialized frame threw: the generator finishes, as
    /// `resume_generator_step` finishes it, and the native activation ends; the caller's
    /// unwind goes on with the error.
    pub(in crate::vm) fn abandon_materialized_generator_step(&mut self, _resume: GeneratorResume) {
        let generator = self
            .pop_host_frame()
            .expect("a resumed generator's activation");
        self.complete_generator(generator);
    }

    pub(in crate::vm) fn generator_prototype_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let is_running = match self.core.heap.iterator(receiver) {
            Some(IteratorRecord {
                kind: IteratorKind::Generator,
                ext,
                ..
            }) => ext.generator.as_ref().map(|record| record.is_executing()),
            _ => None,
        };
        let Some(is_running) = is_running else {
            let name = match native {
                Native::GeneratorNext => "next",
                Native::GeneratorReturn => "return",
                Native::GeneratorThrow => "throw",
                _ => unreachable!(),
            };
            return Err(self.type_error(
                p,
                format!("Generator.prototype.{name} called on incompatible receiver"),
            ));
        };
        if is_running {
            return Err(self.type_error(p, "Generator is already executing".into()));
        }
        match native {
            Native::GeneratorNext => self.generator_next(p, receiver, args),
            Native::GeneratorReturn => self.generator_return(p, receiver, args),
            Native::GeneratorThrow => self.generator_throw(p, receiver, args),
            _ => unreachable!(),
        }
    }

    pub(in crate::vm) fn generator_throw(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.generator_kind(generator)?;
        if kind == IteratorKind::AsyncGenerator {
            if let Some((iterator, destination)) = self.yield_star_iterator(generator) {
                self.async_generator_delegate(p, generator, iterator, destination, value, true)
            } else {
                self.async_generator_throw_request(p, generator, value)
            }
        } else if let Some((iterator, destination)) = self.yield_star_iterator(generator) {
            self.throw_into_yield_star(p, generator, iterator, destination, value)
        } else {
            self.resume_generator(
                p,
                generator,
                &[],
                Some(JsError::thrown(value, "generator throw".into())),
            )
        }
    }

    /// Queues a `throw` request on an async generator that delegates to no iterator: its promise is
    /// rejected when the generator is done, else the request waits or runs as its state allows.
    fn async_generator_throw_request(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        let (running, done) = self
            .generator_record_mut(generator)
            .map(|record| (record.is_executing(), record.is_completed()))
            .ok_or_else(|| JsError("async generator receiver is invalid".into()))?;
        if running {
            self.generator_record_mut(generator)
                .expect("async generator record exists")
                .requests
                .push_back(AsyncGeneratorRequest {
                    operation: AsyncGeneratorOperation::Throw,
                    promise,
                    value,
                });
        } else if done {
            self.promise_settle(p, promise, PromiseState::Rejected, value)?;
        } else {
            self.async_generator_throw_ready(p, generator, value, promise)?;
        }
        Ok(promise)
    }

    pub(super) fn generator_kind(&self, generator: Value) -> Result<IteratorKind, JsError> {
        match self.core.heap.iterator(generator) {
            Some(IteratorRecord { kind, .. })
                if matches!(kind, IteratorKind::Generator | IteratorKind::AsyncGenerator) =>
            {
                Ok(*kind)
            }
            _ => Err(JsError("generator receiver is invalid".into())),
        }
    }

    pub(super) fn close_generator(&mut self, generator: Value) -> Result<(), JsError> {
        let Some(record) = self.generator_record_mut(generator) else {
            return Err(JsError("generator receiver is invalid".into()));
        };
        if record.is_executing() {
            return Err(JsError("generator is already running".into()));
        }
        record.complete();
        Ok(())
    }

    pub(in crate::vm) fn generator_next(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.resume_generator(p, generator, args, None)
    }

    pub(super) fn resume_generator(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
        initial_error: Option<JsError>,
    ) -> Result<Value, JsError> {
        match self.resume_generator_step(p, generator, args, initial_error)? {
            GeneratorStep::Yielded(value) => self.iterator_result(value, false),
            GeneratorStep::Done(value) => self.iterator_result(value, true),
            GeneratorStep::Delegated(result) => Ok(result),
        }
    }

    /// Resumes `generator` as `next`, `return` or `throw` do, and says how it stopped, so a
    /// caller that only reads the result's `value` and `done` (`Vm::generator_iteration_step`)
    /// need not allocate one. The step is the resumption every suspended activation takes
    /// (`Vm::resume_suspended`), a lane run rooted at the generator's record, in its realm.
    pub(in crate::vm) fn resume_generator_step(
        &mut self,
        p: &ResidualProgram,
        generator: Value,
        args: &[Value],
        initial_error: Option<JsError>,
    ) -> Result<GeneratorStep, JsError> {
        let (realm, done, unstarted) = self.generator_resumption(generator)?;
        if done {
            return initial_error.map_or(Ok(GeneratorStep::Done(Value::UNDEFINED)), Err);
        }
        let owner = StopOwner::Generator(generator);
        if self.job_frame(owner.job()).is_none() {
            return Err(JsError("generator is suspended".into()));
        }
        if unstarted && let Some(error) = initial_error {
            return self.close_unstarted_generator(generator, error);
        }
        let how = match initial_error {
            None => JobResume::Sends(args.first().copied().unwrap_or(Value::UNDEFINED)),
            Some(error) => JobResume::Throws(error),
        };
        let previous_global = self.switch_realm_global(realm);
        let step = self.resume_suspended(p, owner, how);
        self.switch_realm_global(previous_global);
        Ok(step?.expect("a sync generator's stop is its step"))
    }

    /// What a resumption of `generator` finds: its realm, whether it has completed and whether
    /// it has not started; an error where it is no generator or is running.
    pub(super) fn generator_resumption(
        &mut self,
        generator: Value,
    ) -> Result<(Value, bool, bool), JsError> {
        let Some(record) = self.generator_record_mut(generator) else {
            return Err(JsError("generator receiver is invalid".into()));
        };
        if record.is_executing() {
            return Err(JsError("generator is already running".into()));
        }
        let unstarted = record.suspended_continuation().is_some_and(|continuation| {
            matches!(continuation.completion, Completion::GeneratorStart)
        });
        Ok((record.realm, record.is_completed(), unstarted))
    }

    /// An abrupt completion `error` of a generator that has not started: it closes without
    /// running, leaving no frame, and the caller raises the error.
    pub(super) fn close_unstarted_generator(
        &mut self,
        generator: Value,
        error: JsError,
    ) -> Result<GeneratorStep, JsError> {
        let continuation = self
            .generator_record_mut(generator)
            .and_then(GeneratorRecord::take_suspended);
        if let Some(continuation) = continuation {
            self.pool_frame(
                continuation
                    .frame
                    .into_frame(self.call_stack.with_stack.len()),
            );
        }
        self.close_generator(generator)?;
        Err(error)
    }

    /// The step of `generator` whose frame yielded a value, `(value, destination)`, the register its
    /// next sent value goes to: the frame is the generator's continuation, and a `yield*` passes its
    /// delegate's own result on (`Vm::settle_stop`).
    pub(in crate::vm) fn park_generator_frame(
        &mut self,
        generator: Value,
        frame: Box<Frame>,
        (value, destination): (Value, crate::bytecode::Register),
        delegated_result: Option<Value>,
    ) -> GeneratorStep {
        let continuation = self.suspend_activation(
            frame,
            Completion::Yield(value),
            Some(destination),
            Value::UNDEFINED,
        );
        if let Some(record) = self.generator_record_mut(generator) {
            record.suspend(continuation);
        }
        match delegated_result {
            Some(result) => GeneratorStep::Delegated(result),
            None => GeneratorStep::Yielded(value),
        }
    }

    pub(in crate::vm) fn complete_generator(&mut self, generator: Value) {
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
    }
}
