//! The known-function call forms: a call of the function a record names, with no receiver, and its proper tail call.

use super::*;

impl Vm {
    /// A call of the function the record names (`Callee::Known`), with no receiver: a wasm program's call
    /// compiled or pushed as its frame, else the function's JIT entry, else the user call (or its tail call).
    pub(super) fn call_known_form(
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
        self.known_user_call(p, f, i, pc, allow_inline_calls)
    }

    /// The user call of a known function over the caller's window: a proper tail call, else the call whose
    /// result is written to the record's register or returned from the frame.
    fn known_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let window = i.call_window();
        let register_arguments: *const [Value] = self.register_window(f, window);
        let parent = self
            .owner_capture_env(VarOwner::Frame(f), 0)
            .unwrap_or(self.frames[f].env);
        self.profile.call_target(1, usize::from(window.count));
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let proper_tail = self.known_call_is_proper_tail(p, f, i, pc);
        // A proper tail call recycles the caller's registers before it binds the arguments, so only
        // that path copies the window; every other call borrows it, as the tier's direct call does.
        // SAFETY: the window lies in the caller frame, whose registers the callee's setup and call do not write.
        let copied =
            proper_tail.then(|| CallArguments::from_slice(unsafe { &*register_arguments }));
        let args: &[Value] = match &copied {
            Some(arguments) => arguments.as_slice(),
            None => unsafe { &*register_arguments },
        };
        if proper_tail {
            return self.known_proper_tail(p, f, i, parent, args);
        }
        self.run_non_tail_known_user_call(p, f, i, pc, parent, args, allow_inline_calls)
    }

    fn run_non_tail_known_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        parent: Value,
        args: &[Value],
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        let function = u32::from(i.known_function_index());
        if allow_inline_calls
            && let Some(step) =
                self.try_coroutine_in_loop_known_call(p, f, i, pc, function, parent, args)
        {
            return step;
        }
        let value =
            self.call_user_maybe_async(p, function, parent, Value::UNDEFINED, args, CallContext::Internal)?;
        Ok(self.call_completion(f, i, value, TerminalCall::Function))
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
        if !self.call.coroutines.active.is_empty() {
            return None;
        }
        let window = i.call_window();
        let argument_start = usize::from(window.base);
        let argument_end = argument_start + usize::from(window.count);
        let call_arguments: *const [Value] =
            &self.frames[f].registers[argument_start..argument_end];
        // SAFETY: the window lies in the caller frame, which the tier's direct call
        // only reads.
        let value = self.js_jit_compiled_call(
            p,
            (self.active.program, u32::from(i.known_function_index())),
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
}
