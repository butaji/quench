//! Frame pushes: the frames a materialized activation pushes onto the activation stack.

use super::*;

#[quench_macros::ext(DispatchFastFramePushes)]
impl Vm {
    /// Makes `program` the active program, which an activation's frame belongs to and its push makes active,
    /// and gives its residual: a call into another program sets the caller's aside as the general loop's push does.
    fn activation_code<'a>(&mut self, program: ProgramId) -> &'a ResidualProgram {
        self.set_active_program(program);
        // SAFETY: the program store keeps the residual for the lane run.
        let Some(code) = self.programs.residual(program).map(std::ptr::from_ref) else {
            unreachable!("an activation runs a function of a program the store holds");
        };
        unsafe { &*code }
    }

    /// The program a materialized activation's caller ran in, set aside when the activation runs another
    /// program (`SavedProgram`), with the executing program taking the activation's.
    fn activation_caller_program(
        &mut self,
        executing_program: *mut quench_runtime::vm::dispatch_frame::ExecutingProgram,
        activation: &Activation,
        program: ProgramId,
    ) -> Option<quench_runtime::vm::dispatch_frame::SavedProgram> {
        (program != activation.caller_program()).then(|| {
            // SAFETY: the general loop's executing program outlives the lane run.
            let executing = unsafe { &mut *executing_program };
            debug_assert_eq!(executing.id, activation.caller_program());
            let retained = self.programs.get(program);
            let saved = quench_runtime::vm::dispatch_frame::SavedProgram {
                id: executing.id,
                retained: std::mem::replace(&mut executing.retained, retained),
            };
            executing.id = program;
            saved
        })
    }

    /// The completion of a materialized activation's frame, which its kind and side payload name.
    fn activation_completion(
        &mut self,
        steps: &mut std::vec::IntoIter<LaneArrayStep>,
        activation: &Activation,
        payload: SidePayload,
        state: ActivationState,
    ) -> CallCompletion {
        match activation.script().map(|script| script.completion) {
            Some(completion) if completion.constructs() => CallCompletion::Constructor(state.this),
            Some(Completion::SettlesPromise) => {
                CallCompletion::Promise(self.settling_root(payload.settles()))
            }
            Some(Completion::AsyncRequest) => {
                CallCompletion::AsyncRequest(self.settling_root(payload.settles()))
            }
            Some(Completion::ArrayStep) => {
                let step = steps
                    .next()
                    .expect("each array step activation has its entry");
                CallCompletion::ArrayStep(Box::new(self.array_step_call(
                    step.iteration,
                    step.element,
                    step.index,
                )))
            }
            Some(Completion::ToWasm) => CallCompletion::ToWasm(payload.to_wasm().result),
            other => match *activation.kind() {
                ActivationKind::WasmEntry { result, .. } => CallCompletion::WasmExport(result),
                _ => setters::frame_completion(other, payload),
            },
        }
    }

    /// The frame of a materialized activation, by its kind; its guest-call guard, which the pending call takes.
    fn push_activation_frame(
        &mut self,
        run: &MaterializeRun,
        frame: &ActivationFrame,
        pending: &mut Vec<PendingGeneralCall>,
        ret: &mut ReturnRecord,
    ) -> Option<quench_runtime::stack::GuestCallGuard> {
        match *frame.activation.kind() {
            // A windowed activation's frame is its owner's, which takes the iterators its loops pushed.
            ActivationKind::Script(script) if script.completion.is_windowed() => {
                self.push_windowed_frame(run, frame, script)
            }
            ActivationKind::Script(script) => {
                self.push_script_frame(run, frame, script, pending, ret)
            }
            ActivationKind::Native => {
                unreachable!("native frames link before the activations become frames")
            }
            ActivationKind::Wasm { .. } => {
                // The lane reserved this payload while it was frameless; its materialized
                // frame holds the same weighted guard until the call returns.
                let env = self.frames[run.caller].env;
                Some(self.push_wasm_frame_with_registers(
                    frame.code,
                    env,
                    frame.activation.function(),
                    frame.window,
                ))
            }
            // The export's frame, as `lane_wasm_export_frame` pushes it when it cannot
            // activate the callee: over the instance environment, with the pending call
            // that converts its result.
            ActivationKind::WasmEntry { instance, .. } => {
                Some(self.push_wasm_frame_with_registers(
                    frame.code,
                    instance,
                    frame.activation.function(),
                    frame.window,
                ))
            }
        }
    }

    /// The frame of a windowed script activation, which is its owner's: it takes the iterators and scope
    /// objects its loops pushed, and its guest-call guard.
    fn push_windowed_frame(
        &mut self,
        run: &MaterializeRun,
        frame: &ActivationFrame,
        script: ScriptActivation,
    ) -> Option<quench_runtime::stack::GuestCallGuard> {
        let owned = run
            .iterators
            .iter()
            .filter(|(owner, _)| *owner == frame.depth)
            .map(|(_, iterator)| *iterator);
        let entered = run
            .scopes
            .iter()
            .filter(|(owner, _)| *owner == frame.depth)
            .map(|(_, object)| *object);
        self.push_window_frame(run.root, &script, owned, entered);
        quench_runtime::stack::GuestCallGuard::enter().ok()
    }

    /// The values a script activation passes its frame's parameters: a forwarding activation kept them after
    /// its registers, one with an environment after its environment and locals, and any other passed them
    /// from the front of its window.
    fn passed_values<'a>(frame: &ActivationFrame<'a>, script: ScriptActivation) -> &'a [Value] {
        let argc = usize::from(script.argc);
        if script.forwards {
            // SAFETY: the window holds the registers, then the `argc` kept values.
            &(unsafe { frame.activation.window(frame.count + argc) })[frame.count..]
        } else if script.environment {
            // After its environment and locals (`activate_environment_in_lane`).
            let kept = frame.count
                + usize::from(WINDOW_LOCALS)
                + usize::from(
                    frame
                        .code
                        .function(frame.activation.function() as usize)
                        .locals,
                );
            // SAFETY: the window holds them, then the `argc` kept values.
            &(unsafe { frame.activation.window(kept + argc) })[kept..]
        } else {
            &frame.window[..argc]
        }
    }

    /// The frame of a script activation that is not windowed: a construction's forwarder first makes its
    /// skipped constructor's frame, then the activation's own, with its environment, iterators and scope objects.
    fn push_script_frame(
        &mut self,
        run: &MaterializeRun,
        frame: &ActivationFrame,
        script: ScriptActivation,
        pending: &mut Vec<PendingGeneralCall>,
        ret: &mut ReturnRecord,
    ) -> Option<quench_runtime::stack::GuestCallGuard> {
        let argc = usize::from(script.argc);
        let passed = Self::passed_values(frame, script);
        if script.completion == Completion::Forwarder {
            self.push_forwarder_frame(frame, passed, pending, ret);
        }
        self.push_script_frame_with_registers(
            frame.code,
            frame.activation.function(),
            frame.state.env,
            frame.state.this,
            if script.completion.constructs() {
                CallContext::user_function(frame.activation.function(), script.callee).constructed()
            } else {
                CallContext::user_function(frame.activation.function(), script.callee)
            },
            passed,
            frame.window,
        );
        if script.environment {
            self.materialize_environment_frame(
                frame.code,
                frame.activation,
                (frame.state.program, frame.state.env, frame.state.this),
                argc,
            );
        }
        // Its frame closes the iterators its loops pushed (`LaneStack::iterators`).
        let pushed = self
            .frames
            .last_mut()
            .expect("the activation pushed a frame");
        pushed.active_iterators.extend(
            run.iterators
                .iter()
                .filter(|(owner, _)| *owner == frame.depth)
                .map(|(_, iterator)| *iterator),
        );
        // The scope chain it entered sits on the VM's scope stack above its base.
        self.with_stack.extend(
            run.scopes
                .iter()
                .filter(|(owner, _)| *owner == frame.depth)
                .map(|(_, object)| *object),
        );
        // The activation counted within `LaneStack::activation_limit`; its frame
        // takes the guest-call guard its push would have.
        quench_runtime::stack::GuestCallGuard::enter().ok()
    }

    /// A construction's forwarder activation becomes the frame its forwarding constructor would have been,
    /// pending at its forwarding call, whose dead registers hold `undefined`; the method's frame then runs
    /// inside it, so the return record moves to the method's call.
    fn push_forwarder_frame(
        &mut self,
        frame: &ActivationFrame,
        passed: &[Value],
        pending: &mut Vec<PendingGeneralCall>,
        ret: &mut ReturnRecord,
    ) {
        // A native frame's is its descriptor's (`NativeFrames`), which no entry holds.
        // SAFETY: a native frame's callee outlives the run.
        let forwarder = unsafe { frame.activation.callee.as_ref() }
            .map_or_else(|| frame.payload.forwarder(), |callee| callee.forwarder)
            .expect("each forwarder activation has its skipped constructor");
        let constructor_registers =
            vec![
                Value::UNDEFINED;
                usize::from(frame.code.function(forwarder.function as usize).registers)
            ];
        self.push_script_frame_with_registers(
            frame.code,
            forwarder.function,
            forwarder.env,
            frame.state.this,
            CallContext::user_function(forwarder.function, forwarder.callee).constructed(),
            passed,
            &constructor_registers,
        );
        pending.push(PendingGeneralCall {
            caller: ret.caller,
            caller_cursor: None,
            call_pc: ret.call_pc as u32,
            destination: ret.result & quench_runtime::bytecode::REGISTER_MASK,
            completion: CallCompletion::Constructor(frame.state.this),
            returns: ret.result & quench_runtime::bytecode::RETURN_REGISTER != 0,
            call_guard: quench_runtime::stack::GuestCallGuard::enter().ok(),
            caller_program: None,
        });
        ret.caller = ret.caller.wrapping_add(1);
        ret.call_pc = forwarder.method.call_pc as usize;
        ret.result = forwarder.method.call_result;
        self.frames[ret.caller].pc = ret.call_pc + 1;
        self.frames[ret.caller].pc_is_resume = true;
    }

    /// Gives the frame an environment activation became its environment and locals: the frame its
    /// promotion would have made, `argc` values having been passed to `activation`.
    fn materialize_environment_frame(
        &mut self,
        code: &ResidualProgram,
        activation: &Activation,
        (program, env, this): (ProgramId, Value, Value),
        argc: usize,
    ) {
        // The frame its promotion would have made: the environment it holds,
        // and its locals.
        let held = usize::from(code.function(activation.function() as usize).registers);
        // SAFETY: the activation's window, intact.
        let environment = unsafe {
            window_environment(
                self,
                code,
                activation.window_ptr().add(held),
                activation.function(),
                env,
                program,
                this,
                None,
            )
        };
        let frame = self
            .frames
            .last_mut()
            .expect("the activation pushed a frame");
        frame.env = environment;
        frame.captured = true;
        let locals = held + usize::from(WINDOW_LOCALS);
        let count = frame.locals.len();
        // The activation never binds `arguments`: its body only reads the
        // values passed and its parameters (`Function::reads_passed_arguments_only`),
        // so the object the push made from the values is the binding, with
        // each element a parameter aliases holding that parameter now.
        let body = code.function(activation.function() as usize);
        let arguments = body.arguments_slot.map(usize::from);
        let object = arguments.map(|slot| frame.locals[slot]);
        // SAFETY: the window holds the environment's locals after the registers.
        frame
            .locals
            .copy_from_slice(&unsafe { activation.window(locals + count) }[locals..]);
        if let (Some(slot), Some(object)) = (arguments, object) {
            frame.locals[slot] = object;
            if body.arguments_alias_parameters() {
                for parameter in 0..usize::from(body.params).min(argc) {
                    // SAFETY: as the locals' read.
                    let value =
                        unsafe { activation.window(locals + parameter + 1) }[locals + parameter];
                    self.store_mapped_argument(object, parameter, value);
                }
            }
        }
    }
}
