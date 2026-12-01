//! Generator and async generator: resumption steps.

use super::*;

impl Vm {
    /// The result of a generator step `resume`, whose activation became a frame (the lane's
    /// activations materialize from the record, `push_generator_window_frame`) and whose popped
    /// `frame` stopped at `stop` with `value`, as `resume_generator_step` finishes it: a
    /// yield keeps the frame as the generator's continuation and a return finishes the
    /// generator, each leaving the native activation; the step's iterator result, or the
    /// delegate's own result a `yield*` passes on.
    pub fn finish_materialized_generator_step(
        &mut self,
        mut frame: Box<Frame>,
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
                frame.with_objects = self.with_stack.split_off(frame.with_base);
                if let Some(record) = self.generator_record_mut(generator) {
                    record.suspend(Continuation::suspend(
                        frame,
                        Completion::Yield(value),
                        Some(destination),
                        Value::UNDEFINED,
                    ));
                }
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
                if let Some(record) = self.generator_record_mut(generator) {
                    record.complete();
                }
                true
            }
        };
        self.generator_step_result(value, done, resume.reuses_result)
    }

    /// A generator step `resume` whose materialized frame threw: the generator finishes, as
    /// `resume_generator_step` finishes it, and the native activation ends; the caller's
    /// unwind goes on with the error.
    pub(in crate::vm) fn abandon_materialized_generator_step(&mut self, _resume: GeneratorResume) {
        let generator = self
            .pop_host_frame()
            .expect("a resumed generator's activation");
        if let Some(record) = self.generator_record_mut(generator) {
            record.complete();
        }
    }

    pub(in crate::vm) fn generator_prototype_method(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let is_running = match self.heap.iterator(receiver) {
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

    pub fn call_generator(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallContext,
    ) -> Result<Value, JsError> {
        self.profile
            .function(self.active_program.raw(), id as usize);
        let function = &p.function(id as usize);
        let mut frame =
            self.generator_activation_frame(p, id, parent, this, args, context, function)?;
        if function.parameter_end_pc != 0 {
            frame = self.run_parameter_initialization(p, frame, function)?;
        }
        frame.with_objects =
            self.captured_with_objects_for_function(parent, function.inherited_with_scope, p.kind);
        let function_object = context.callee();
        let (generator_prototype, realm) =
            self.generator_prototype_and_realm(p, function, function_object)?;
        let mut object = Self::empty_object(generator_prototype);
        if let Some(function) = function_object {
            self.capture_constructed_name(&mut object, function, true);
        }
        self.allocate_generator(object, function.is_async, frame, realm)
    }

    /// The activation frame of generator function `id` called with `this` and `args` from `parent`, its
    /// parameters placed, which is suspended at its start (`GeneratorStart`).
    fn generator_activation_frame(
        &mut self,
        p: &ResidualProgram,
        id: u32,
        parent: Value,
        this: Value,
        args: &[Value],
        context: CallContext,
        function: &crate::bytecode::Function,
    ) -> Result<Box<Frame>, JsError> {
        let mut frame = self.pooled_frame();
        self.fill_generator_locals(&mut frame, function, args);
        if let Some(slot) = function.self_binding_slot {
            frame.locals[usize::from(slot)] = context.callee().unwrap_or(Value::UNDEFINED);
        }
        if let Some(slot) = function.arguments_slot {
            self.initialize_generator_arguments(&mut frame, slot, function, args, context)?;
        }
        self.initialize_frame_invocation(p, &mut frame, function, context, args);
        frame.function = id;
        frame.program = self.active_program;
        frame.pc = 0;
        frame.pc_is_resume = true;
        frame.binding_site_pc = None;
        frame.env = parent;
        frame.this = self.call_this_value(this, function.strict)?;
        self.initialize_activation_bindings(&mut frame, false, Value::UNDEFINED, true);
        frame.captured = false;
        frame.with_base = self.with_stack.len();
        frame.reserve_suspension_window(function);
        // A generator's register file is filled whole, since its suspended registers are
        // scanned whole (`prepare_registers_for`), so a promoted parameter's register is
        // written by this fill and then by `place_parameters`, the one parameter pass here.
        frame.prepare_registers(function.registers, function.initial_register);
        frame.place_parameters(function, args);
        Ok(frame)
    }

    /// Runs the parameter initialization of generator `frame` to its end, returning the frame; on any
    /// outcome but completion the frame is pooled and the call fails.
    fn run_parameter_initialization(
        &mut self,
        p: &ResidualProgram,
        mut frame: Box<Frame>,
        function: &crate::bytecode::Function,
    ) -> Result<Box<Frame>, JsError> {
        self.frames.push(frame);
        let result = self.run_frame_general_until::<true>(
            p,
            self.frames.len() - 1,
            Some(function.parameter_end_pc as usize),
            None,
            None,
        );
        frame = self.frames.pop().expect("generator parameter frame exists");
        match result {
            Ok(FrameOutcome::ParameterInitializationComplete) => {}
            Ok(_) => {
                self.pool_frame(frame);
                return Err(JsError(
                    "generator parameter initialization suspended unexpectedly".into(),
                ));
            }
            Err(error) => {
                self.pool_frame(frame);
                return Err(error);
            }
        }
        Ok(frame)
    }

    /// Fills the locals of generator activation `frame`: every local undefined, then the fixed parameters
    /// from `args`, and the rest parameter's array.
    fn fill_generator_locals(
        &mut self,
        frame: &mut Box<Frame>,
        function: &crate::bytecode::Function,
        args: &[Value],
    ) {
        // Every local starts undefined, written once, a pooled frame's old values included.
        frame.locals.clear();
        frame
            .locals
            .resize(function.locals as usize, Value::UNDEFINED);
        let fixed = usize::from(function.params) - usize::from(function.rest);
        for index in 0..fixed {
            frame.locals[index] = args.get(index).copied().unwrap_or(Value::UNDEFINED);
        }
        if function.rest {
            frame.locals[fixed] = self.heap.alloc_array(crate::heap::ArrayObject::new(
                Self::empty_object(self.array_proto),
                args.get(fixed..).unwrap_or_default().to_vec(),
            ));
        }
    }

    /// Creates the `arguments` object of generator activation `frame` in its `slot`, and initializes it
    /// for `function` called with `args` (a mapped object when the parameters alias it).
    fn initialize_generator_arguments(
        &mut self,
        frame: &mut Box<Frame>,
        slot: u16,
        function: &crate::bytecode::Function,
        args: &[Value],
        context: CallContext,
    ) -> Result<(), JsError> {
        let mapped = function.arguments_are_mapped();
        let arguments = self.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.object_proto),
            args.to_vec(),
        ));
        frame.locals[usize::from(slot)] = arguments;
        self.initialize_arguments_object(arguments, context.callee(), args, mapped)?;
        if function.arguments_alias_parameters()
            && let Some(object) = self.object_data_mut(arguments)
        {
            object.set_arguments_map((0..function.params.min(args.len() as u16)).collect());
        }
        Ok(())
    }

    /// Allocates the generator object `object` of a generator function's activation `frame`, suspended at
    /// its start in `realm`.
    fn allocate_generator(
        &mut self,
        object: Object,
        is_async: bool,
        frame: Box<Frame>,
        realm: Value,
    ) -> Result<Value, JsError> {
        let generator = self.heap.alloc_iterator(IteratorRecord {
            object,
            source: Value::NULL,
            kind: if is_async {
                IteratorKind::AsyncGenerator
            } else {
                IteratorKind::Generator
            },
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt::default(),
        });
        let Some(IteratorRecord { source, ext, .. }) = self.heap.iterator_mut(generator) else {
            self.pool_frame(frame);
            return Err(JsError(
                "generator allocation lost its iterator cell".into(),
            ));
        };
        *source = generator;
        ext.generator = Some(Box::new(GeneratorRecord::new(
            Continuation::suspend(frame, Completion::GeneratorStart, None, Value::UNDEFINED),
            realm,
        )));
        Ok(generator)
    }

    /// The realm a generator function's object is created in, and the prototype it inherits: the
    /// function's own `prototype` object when it has one, else the realm's default generator prototype.
    fn generator_prototype_and_realm(
        &mut self,
        p: &ResidualProgram,
        function: &crate::bytecode::Function,
        function_object: Option<Value>,
    ) -> Result<(Value, Value), JsError> {
        let realm = function_object
            .map(|function| self.function_realm(p, function))
            .transpose()?
            .unwrap_or(self.realm.globals);
        let realm_prototypes = self
            .realm
            .intrinsics
            .iterator_prototypes
            .get(&realm)
            .copied();
        let default_prototype = realm_prototypes
            .map(|prototypes| {
                if function.is_async {
                    prototypes.async_generator
                } else {
                    prototypes.generator
                }
            })
            .unwrap_or(if function.is_async {
                self.async_generator_proto
            } else {
                self.generator_proto
            });
        let prototype_atom = self.prototype_atom();
        // A generator function's own `prototype` is a non-configurable data property, read
        // through its shape's memo (`own_function_prototype_data`).
        let generator_prototype = function_object
            .and_then(|function| {
                self.own_function_prototype_data(function, prototype_atom)
                    .or_else(|| self.own_property(function, prototype_atom))
            })
            .filter(|prototype| self.object_data(*prototype).is_some())
            .unwrap_or(default_prototype);
        Ok((generator_prototype, realm))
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
        match self.heap.iterator(generator) {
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
            self.pool_frame(continuation.frame.into_frame(self.with_stack.len()));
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
