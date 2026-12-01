//! The general forms of the call-family records (`staged::invoke::general_call_form`), which the call row
//! runner runs on the interpreter's frame where the staged row declines (`InterpreterFrame::call_row`): a plain,
//! forwarding, spread-array or spread-iterable call, a call of a known function, the two method calls, a
//! construction (plain, applied or `super(...)`) and a first-call stub. Each is the body its opcode's arm had in
//! `Vm::step`, over the operands the record names; `pc` is the record's resume PC.

use super::*;
use crate::staged::invoke::CallForm;

mod wasm_known;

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
    /// The general form `form` of the call-family record `i`, run by frame `f` at resume PC `pc`. The form's
    /// completion is `Continue` once its result is written, `Return` where the call returns from the frame, or
    /// the activation or tail call it pushed.
    pub(in crate::vm) fn call_form_step(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        form: CallForm,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        match form {
            CallForm::Plain | CallForm::Forwarding | CallForm::Array | CallForm::Spread => {
                self.call_window_form(p, f, form, i, pc, allow_inline_calls)
            }
            CallForm::Known => self.call_known_form(p, f, i, pc, allow_inline_calls),
            CallForm::Method => self.call_method_form(p, f, i, pc),
            CallForm::ThisMethod => self.call_this_method_form(p, f, i, pc),
            CallForm::Construct => self.construct_form(p, f, i, pc, allow_inline_calls),
            CallForm::FirstChunk => self
                .call_first_chunk(p, f, i, pc)
                .map(|()| StepResult::Continue),
        }
    }

    /// The calls through registers: a plain call (direct eval included), a forwarding call that passes the
    /// activation's `arguments`, and the calls of a spread array or iterable. The callee and receiver are
    /// registers, and the arguments are the window, the array's elements or the iterable's values.
    fn call_window_form(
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
        self.profile.call_source(CallSource::Dynamic);
        let call = self.prepare_window_call(p, f, form, i, pc)?;
        if let Some(step) = self.tail_window_call(p, &call)? {
            return Ok(step);
        }
        let discarded_wasm_frame = self.discard_returned_wasm_frame(p, f, i);
        if allow_inline_calls
            && !call.direct_eval
            && let Some(result) = self.try_inline_call_apply(p, f, i, pc)
        {
            self.restore_eval_flags(call.previous_eval);
            return result;
        }
        let called = if discarded_wasm_frame {
            self.call_value(p, call.callee, call.this, call.args())
        } else {
            self.call_value_from_frame(p, call.callee, call.this, call.args())
        };
        let value = self.end_window_call(&call, called)?;
        if i.returns_from_frame() {
            self.profile.terminal_call(TerminalCall::Function);
            return Ok(StepResult::Return(value));
        }
        self.write(f, i.result_register(), value);
        Ok(StepResult::Continue)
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
        debug_assert_eq!(caller.program, self.active_program);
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
        let previous_eval = (self.direct_eval, self.parameter_eval);
        let previous_this = (direct_eval && !this.is_undefined())
            .then(|| std::mem::replace(&mut self.frames[f].this, this));
        // The dispatch loop offers every plain call to `try_inline_user_call` first.
        // Compilation flags every call that falls into a return of its result.
        self.direct_eval = direct_eval;
        self.parameter_eval = parameter_eval;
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
        (self.direct_eval, self.parameter_eval) = previous;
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
        self.profile.terminal_call(TerminalCall::Function);
        Ok(Some(StepResult::TailCall))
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
        let Some(CallTarget::User(program_id, id, env)) = self.call_target(callee).ok() else {
            return Ok(None);
        };
        if program_id != self.frames[f].program
            || p.function(id as usize).is_async
            || p.function(id as usize).is_generator
        {
            return Ok(None);
        }
        self.with_call_roots(
            [callee, this]
                .into_iter()
                .chain(call.args().iter().copied()),
            |vm| {
                vm.prepare_user_tail(
                    p,
                    f,
                    id,
                    env,
                    this,
                    call.args(),
                    CallContext::Function(callee),
                )
            },
        )?;
        self.restore_eval_flags(call.previous_eval);
        self.profile.terminal_call(TerminalCall::Function);
        Ok(Some(StepResult::TailCall))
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

    /// A call of the function the record names (`Callee::Known`), with no receiver: a wasm program's call
    /// compiled or pushed as its frame, else the function's JIT entry, else the user call (or its tail call).
    fn call_known_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        if allow_inline_calls
            && p.kind == crate::bytecode::ProgramKind::Wasm
            && !i.returns_from_frame()
        {
            return self.call_known_wasm_frame(p, f, i, pc);
        }
        self.profile.call_source(CallSource::Known);
        if let Some(value) = self.known_jit_call(p, f, i) {
            self.write(f, i.result_register(), value);
            return Ok(StepResult::Continue);
        }
        self.known_user_call(p, f, i, pc)
    }

    /// The user call of a known function over the caller's window: a proper tail call, else the call whose
    /// result is written to the record's register or returned from the frame.
    fn known_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Result<StepResult, JsError> {
        let window = i.call_window();
        let function_index = i.known_function_index();
        let register_arguments: *const [Value] = self.register_window(f, window);
        let parent = self
            .owner_capture_env(VarOwner::Frame(f), 0)
            .unwrap_or(self.frames[f].env);
        self.profile.call_target(1, usize::from(window.count));
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let proper_tail = self.known_call_is_proper_tail(p, f, i, pc);
        // A proper tail call recycles the caller's register buffer before it binds the
        // arguments, so only that path copies the window. Every other call borrows it, as the
        // tier's direct call does: the caller's registers are not written during the call.
        // SAFETY: the window lies in the caller frame, whose registers are not written while
        // the callee's setup and call run.
        let copied =
            proper_tail.then(|| CallArguments::from_slice(unsafe { &*register_arguments }));
        let args: &[Value] = match &copied {
            Some(arguments) => arguments.as_slice(),
            None => unsafe { &*register_arguments },
        };
        if proper_tail {
            return self.known_proper_tail(p, f, i, parent, args);
        }
        let value = self.call_user_maybe_async(
            p,
            u32::from(function_index),
            parent,
            Value::UNDEFINED,
            args,
            CallContext::Internal,
        )?;
        if i.returns_from_frame() {
            self.profile.terminal_call(TerminalCall::Function);
            return Ok(StepResult::Return(value));
        }
        self.write(f, i.result_register(), value);
        Ok(StepResult::Continue)
    }

    /// The proper tail call of a known function: the callee's frame replaces the caller's (`prepare_user_tail`).
    fn known_proper_tail(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        parent: Value,
        args: &[Value],
    ) -> Result<StepResult, JsError> {
        self.prepare_user_tail(
            p,
            f,
            u32::from(i.known_function_index()),
            parent,
            Value::UNDEFINED,
            args,
            CallContext::Internal,
        )?;
        self.profile.terminal_call(TerminalCall::Function);
        Ok(StepResult::TailCall)
    }

    /// The value of a known call the function's JIT entry runs over the caller's window, or `None` when the
    /// interpreter makes the call.
    fn known_jit_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> Option<Value> {
        let window = i.call_window();
        let argument_start = usize::from(window.base);
        let argument_end = argument_start + usize::from(window.count);
        let call_arguments: *const [Value] =
            &self.frames[f].registers[argument_start..argument_end];
        // SAFETY: the window lies in the caller frame, which the tier's direct call
        // only reads.
        let value = self.js_jit_compiled_call(
            p,
            (self.active_program, u32::from(i.known_function_index())),
            i.returns_from_frame(),
            unsafe { &*call_arguments },
        )?;
        self.profile.call_target(1, usize::from(window.count));
        Some(value)
    }

    /// Whether the known call at `pc` made by frame `f` is a proper tail call: its program permits the tail,
    /// and the callee is neither async nor a generator.
    fn known_call_is_proper_tail(
        &self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> bool {
        let function_index = i.known_function_index() as usize;
        let tail_call = if p.kind == crate::bytecode::ProgramKind::Wasm {
            i.returns_from_frame()
        } else {
            self.js_tail_call_allowed(p, f, i, pc)
        };
        tail_call
            && !p.function(function_index).is_async
            && !p.function(function_index).is_generator
    }

    /// A method call through its receiver register (`CallMethod`): the method site loads the method.
    fn call_method_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Result<StepResult, JsError> {
        self.profile.call_source(CallSource::Method);
        let this = self.read(f, i.register_b());
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let value = self.call_method_site_safe(p, f, i.method_site_index(), this)?;
        if i.returns_from_frame() {
            self.profile.terminal_call(TerminalCall::Method);
            return Ok(StepResult::Return(value));
        }
        self.write(f, i.result_register(), value);
        Ok(StepResult::Continue)
    }

    /// A method call on the activation's `this` (`CallThisMethod`), its receiver read through the site's path.
    fn call_this_method_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Result<StepResult, JsError> {
        self.profile.call_source(CallSource::ThisMethod);
        let method_site = i.method_site_index();
        let path = p.method_sites[method_site].receiver_path.get();
        let this = if let Some((atom, cache)) = path {
            self.get_field_cached(p, self.frames[f].this, atom, cache)?
        } else {
            self.frames[f].this
        };
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let value = self.call_method_site_safe(p, f, method_site, this)?;
        if i.returns_from_frame() {
            self.profile.terminal_call(TerminalCall::ThisMethod);
            return Ok(StepResult::Return(value));
        }
        self.write(f, i.result_register(), value);
        Ok(StepResult::Continue)
    }

    /// A construction: a plain one with its arguments in registers or an array, which a plain user function
    /// may be pushed for in place, or `super(...)`, which constructs the running activation's parent.
    fn construct_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        self.profile.call_source(CallSource::Construct);
        // A returned construction is pushed too; its caller returns it (`PendingGeneralCall::returns`).
        if allow_inline_calls && let Some(step) = self.try_inline_construct(p, f, i, pc) {
            return step;
        }
        let array_arguments;
        let window_arguments;
        let args: &[Value] = match i.construct_arguments() {
            crate::bytecode::ConstructArguments::Array(register) => {
                let array = self.read(f, register);
                if !self.heap.array(array).is_some() {
                    return Err(JsError("constructor arguments are not an array".into()));
                }
                array_arguments = self.call_argument_list(p, array, false)?;
                array_arguments.as_slice()
            }
            crate::bytecode::ConstructArguments::Registers(window) => {
                window_arguments = CallArguments::from_slice(self.register_window(f, window));
                window_arguments.as_slice()
            }
        };
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let callee = self.read(f, i.register_b());
        let v = if i.is_super_construct() {
            self.construct_super_value(p, callee, args)?
        } else {
            self.construct_value(p, callee, args)?
        };
        if i.returns_from_frame() {
            return Ok(StepResult::Return(v));
        }
        self.write(f, i.result_register(), v);
        Ok(StepResult::Continue)
    }
}
