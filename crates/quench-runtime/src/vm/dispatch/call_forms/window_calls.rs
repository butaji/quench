//! The window forms of the call-family records: a plain, forwarding, spread-array or spread-iterable call
//! through registers, its state before and after the callee runs, and the tail forms that replace the frame.

use super::*;

/// A window call prepared on frame `f` at resume PC `pc` (`prepare_window_call`): its callee and receiver, its
/// arguments, and the interpreter state `end_window_call` puts back.
struct WindowCall {
    f: usize,
    i: WideInstruction,
    pc: usize,
    callee: Value,
    this: Value,
    direct_eval: bool,
    arguments: CallArguments,
    previous_binding_site_pc: Option<Option<u32>>,
    previous_this: Option<Value>,
    previous_eval: (bool, bool),
}

impl WindowCall {
    fn args(&self) -> &[Value] {
        self.arguments.as_slice()
    }
}

impl Vm {
    /// The calls through registers: a plain call (direct eval included), a forwarding call that passes the
    /// activation's `arguments`, and the calls of a spread array or iterable. The callee and receiver are
    /// registers, and the arguments are the window, the array's elements or the iterable's values.
    pub(super) fn call_window_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        form: CallForm,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        if form == CallForm::Forwarding
            && let Some(result) = self.forward_activation_arguments(p, f, i, pc, allow_inline_calls)
        {
            return result;
        }
        let call = self.prepare_window_call(p, f, form, i, pc)?;
        if let Some(step) = self.tail_window_call(p, &call)? {
            return Ok(step);
        }
        self.finish_window_call_body(p, &call, allow_inline_calls)
    }

    fn finish_window_call_body(
        &mut self,
        p: &ResidualProgram,
        call: &WindowCall,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let (f, i, pc) = (call.f, call.i, call.pc);
        let discarded_wasm_frame = self.discard_returned_wasm_frame(p, f, i);
        if allow_inline_calls
            && !call.direct_eval
            && let Some(result) = self.try_inline_call_apply(p, f, i, pc)
        {
            self.restore_eval_flags(call.previous_eval);
            return result;
        }
        if allow_inline_calls
            && !call.direct_eval
            && !discarded_wasm_frame
            && let Some(result) = self.try_coroutine_in_loop_window_call(
                p,
                f,
                i,
                pc,
                call.callee,
                call.this,
                call.args(),
            )
        {
            self.restore_eval_flags(call.previous_eval);
            return result;
        }
        let value = self.run_window_callee(p, call, discarded_wasm_frame)?;
        Ok(self.call_completion(f, i, value))
    }

    /// Runs a prepared window call's callee: from the caller's frame, or by `call_value` where the caller's Wasm
    /// activation was discarded; then puts back the state the call set (`end_window_call`).
    fn run_window_callee(
        &mut self,
        p: &ResidualProgram,
        call: &WindowCall,
        discarded_wasm_frame: bool,
    ) -> Result<Value, JsError> {
        let called = if discarded_wasm_frame {
            self.call_value(p, call.callee, call.this, call.args())
        } else {
            self.call_value_from_frame(p, call.callee, call.this, call.args())
        };
        self.end_window_call(call, called)
    }

    /// The window call's state before its callee runs: a spread's argument list, the callee and receiver, the
    /// caller's resume PC, the direct-eval flags (one of which may raise) and the arguments.
    fn prepare_window_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        form: CallForm,
        i: WideInstruction,
        pc: usize,
    ) -> Result<WindowCall, JsError> {
        let window = i.call_window();
        let spread_arguments = self.spread_window_arguments(p, f, form, window)?;
        let this = self.read(f, i.register_c());
        let callee = self.read(f, i.register_b());
        let caller = &mut *self.frames[f];
        caller.pc = pc;
        caller.pc_is_resume = true;
        debug_assert_eq!(caller.program, self.active.program);
        let direct_eval = i.direct_eval() && self.calls_direct_eval(callee);
        self.check_parameter_eval_arguments(p, f, i, direct_eval)?;
        let (previous_binding_site_pc, previous_this, previous_eval) =
            self.begin_window_call(f, i, pc, direct_eval, this);
        let arguments = spread_arguments
            .unwrap_or_else(|| CallArguments::from_slice(self.register_window(f, window)));
        Ok(WindowCall {
            f,
            i,
            pc,
            callee,
            this,
            direct_eval,
            arguments,
            previous_binding_site_pc,
            previous_this,
            previous_eval,
        })
    }

    /// The argument list a spread form's window names: a spread argument array's values, read before any call
    /// state changes, since reading it can fail. `None` for the forms whose arguments are the window's registers.
    fn spread_window_arguments(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        form: CallForm,
        window: crate::bytecode::RegisterWindow,
    ) -> Result<Option<CallArguments>, JsError> {
        // A spread argument array is read before any call state changes, since
        // reading it can fail; register windows are copied only on the paths that
        // need an owned argument list.
        if form == CallForm::Spread {
            // ArgumentListEvaluation of the one spread: its values, as the argument
            // array a `CallArray` reads, in the window it reads them from.
            let iterable = self.read(f, window.base);
            let array = self.hole_array(0);
            self.write(f, window.base, array);
            self.spread_into_array(p, array, iterable)?;
        }
        if !matches!(form, CallForm::Array | CallForm::Spread) {
            return Ok(None);
        }
        let array = self.read(f, window.base);
        Ok(Some(CallArguments::from_values(
            self.array_value_list(array)?,
        )))
    }

    /// Raises the one syntax error of a direct eval in a function whose parameters' `eval` declares `arguments`.
    fn check_parameter_eval_arguments(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        direct_eval: bool,
    ) -> Result<(), JsError> {
        // The one raise of a function whose parameters' `eval` declares `arguments`
        // (`Function::parameter_eval_arguments_error`): its activations run as any
        // other's until that call, which the lane leaves to this step.
        if direct_eval
            && i.parameter_eval()
            && p.function(self.frames[f].function as usize)
                .parameter_eval_arguments_error
        {
            return Err(self
                .syntax_error_result(p, "arguments binding is not allowed in function parameters")
                .expect_err("syntax_error_result must throw"));
        }
        Ok(())
    }

    /// Sets the eval flags, and the `this` of a direct eval, that the callee runs with, returning what they were.
    fn begin_window_call(
        &mut self,
        f: usize,
        i: WideInstruction,
        pc: usize,
        direct_eval: bool,
        this: Value,
    ) -> (Option<Option<u32>>, Option<Value>, (bool, bool)) {
        let previous_binding_site_pc = if direct_eval {
            Some(self.frames[f].binding_site_pc.replace(pc as u32))
        } else {
            None
        };
        let parameter_eval = direct_eval && i.parameter_eval();
        let previous_eval = (self.eval.direct, self.eval.parameter);
        let previous_this = (direct_eval && !this.is_undefined())
            .then(|| std::mem::replace(&mut self.frames[f].this, this));
        // The call row offers every plain call to its run-time activation first (`Vm::user_call_activation`).
        // Compilation flags every call that falls into a return of its result.
        self.eval.direct = direct_eval;
        self.eval.parameter = parameter_eval;
        (previous_binding_site_pc, previous_this, previous_eval)
    }

    /// Puts back the state `begin_window_call` set, then yields the callee's result.
    fn end_window_call(
        &mut self,
        call: &WindowCall,
        called: Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        if let Some(binding_site_pc) = call.previous_binding_site_pc {
            self.frames[call.f].binding_site_pc = binding_site_pc;
        }
        if let Some(previous_this) = call.previous_this {
            self.frames[call.f].this = previous_this;
        }
        self.restore_eval_flags(call.previous_eval);
        called
    }

    fn restore_eval_flags(&mut self, previous: (bool, bool)) {
        (self.eval.direct, self.eval.parameter) = previous;
    }

    /// The tail forms of a window call: a Wasm call that returns from its frame, or a JavaScript proper tail call.
    fn tail_window_call(
        &mut self,
        p: &ResidualProgram,
        call: &WindowCall,
    ) -> Result<Option<StepResult>, JsError> {
        if p.kind == crate::bytecode::ProgramKind::Wasm {
            return self.wasm_tail_window_call(call);
        }
        self.js_tail_window_call(p, call)
    }

    fn wasm_tail_window_call(&mut self, call: &WindowCall) -> Result<Option<StepResult>, JsError> {
        let (f, callee, this) = (call.f, call.callee, call.this);
        if !call.i.returns_from_frame() {
            return Ok(None);
        }
        let Some(CallTarget::User(program_id, id, env)) = self.call_target(callee).ok() else {
            return Ok(None);
        };
        let program = self
            .programs
            .get(program_id)
            .ok_or_else(|| JsError::validation("missing Wasm tail-call program".into()))?;
        let realm = self
            .heap
            .function(callee)
            .map_or(self.realm.globals, |function| self.record_realm(function));
        let result = self.with_call_roots(
            [callee, this]
                .into_iter()
                .chain(call.args().iter().copied()),
            |vm| {
                vm.set_active_program(program_id);
                vm.switch_realm_global(realm);
                vm.prepare_user_tail(
                    &program,
                    f,
                    id,
                    env,
                    this,
                    call.args(),
                    CallContext::Function(callee),
                )
            },
        );
        self.restore_eval_flags(call.previous_eval);
        result?;
        Ok(Some(StepResult::TailCall))
    }

    fn js_tail_target(
        &self,
        p: &ResidualProgram,
        f: usize,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value, Option<Rc<ResidualProgram>>)> {
        let CallTarget::User(program_id, id, env) = self.call_target(callee).ok()? else {
            return None;
        };
        let realm = self
            .heap
            .function(callee)
            .map_or(self.realm.globals, |func| self.record_realm(func));
        if realm != self.realm.globals {
            return None;
        }
        let retained = if program_id == self.frames[f].program {
            None
        } else {
            Some(self.programs.get(program_id)?)
        };
        let func = retained.as_deref().unwrap_or(p).function(id as usize);
        if func.kind.is_async() || func.kind.is_generator() || func.kind.is_class_constructor() {
            return None;
        }
        Some((program_id, id, env, retained))
    }

    fn js_tail_window_call(
        &mut self,
        p: &ResidualProgram,
        call: &WindowCall,
    ) -> Result<Option<StepResult>, JsError> {
        let (f, callee, this) = (call.f, call.callee, call.this);
        if !self.js_tail_call_allowed(p, f, call.i, call.pc)
            || matches!(self.heap.get(callee), Some(Cell::Proxy { .. }))
        {
            return Ok(None);
        }
        let Some((program_id, id, env, retained)) = self.js_tail_target(p, f, callee) else {
            return Ok(None);
        };
        let caller_program = self.frames[f].program;
        let target_p = retained.as_deref().unwrap_or(p);
        let result = self.with_call_roots(
            [callee, this]
                .into_iter()
                .chain(call.args().iter().copied()),
            |vm| {
                vm.prepare_js_tail_on_program(
                    target_p,
                    caller_program,
                    program_id,
                    f,
                    id,
                    env,
                    callee,
                    this,
                    call.args(),
                )
            },
        );
        self.restore_eval_flags(call.previous_eval);
        result?;
        Ok(Some(StepResult::TailCall))
    }

    fn prepare_js_tail_on_program(
        &mut self,
        target_p: &ResidualProgram,
        caller_program: ProgramId,
        program_id: ProgramId,
        f: usize,
        id: u32,
        env: Value,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Result<(), JsError> {
        if program_id != caller_program {
            self.set_active_program(program_id);
        }
        let prepared = self.prepare_user_tail(
            target_p,
            f,
            id,
            env,
            this,
            args,
            CallContext::Function(callee),
        );
        if prepared.is_err() && program_id != caller_program {
            self.set_active_program(caller_program);
        }
        prepared
    }

    /// Clears a Wasm frame's activation state for a call that returns from it, reporting whether it did.
    fn discard_returned_wasm_frame(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> bool {
        let discarded = p.kind == crate::bytecode::ProgramKind::Wasm && i.returns_from_frame();
        if discarded {
            // Native/host calls need argument roots, not the discarded guest activation.
            self.with_stack.truncate(self.frames[f].with_base);
            let frame = &mut self.frames[f];
            frame.context = CallContext::Internal;
            frame.reflected_parameters = 0;
            frame.original_arguments.clear();
            frame.locals.fill(Value::UNDEFINED);
            frame.registers.fill(Value::UNDEFINED);
            frame.dynamic_bindings.clear();
            frame.active_iterators.clear();
            frame.env = Value::NULL;
            frame.this = Value::UNDEFINED;
            frame.fixed_this = false;
            frame.captured = false;
        }
        discarded
    }
}
