//! The general forms of the call-family records (`staged::invoke::general_call_form`), which the call row
//! runner runs on the interpreter's frame where the staged row declines (`InterpreterFrame::call_row`): a plain,
//! forwarding, spread-array or spread-iterable call, a call of a known function, the two method calls, a
//! construction (plain, applied or `super(...)`) and a first-call stub. Each is the body its opcode's arm had in
//! `Vm::step`, over the operands the record names; `pc` is the record's resume PC.

use super::*;
use crate::staged::invoke::CallForm;

mod known_calls;
mod wasm_known;
mod window_calls;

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
            CallForm::Method => self.call_method_form(p, f, i, pc, allow_inline_calls),
            CallForm::ThisMethod => self.call_this_method_form(p, f, i, pc, allow_inline_calls),
            CallForm::Construct => self.construct_form(p, f, i, pc, allow_inline_calls),
            CallForm::FirstChunk => self
                .call_first_chunk(p, f, i, pc)
                .map(|()| StepResult::Continue),
        }
    }

    /// The step a call's `value` completes: the return from the frame where the call returns from it, else the
    /// write to the record's result register.
    fn call_completion(
        &mut self,
        f: usize,
        i: WideInstruction,
        value: Value,
        terminal: TerminalCall,
    ) -> StepResult {
        if i.returns_from_frame() {
            self.profile.terminal_call(terminal);
            return StepResult::Return(value);
        }
        self.write(f, i.result_register(), value);
        StepResult::Continue
    }

    /// A method call through its receiver register (`CallMethod`): the method site loads the method.
    fn call_method_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        self.profile.call_source(CallSource::Method);
        let this = self.read(f, i.register_b());
        self.finish_method_site_call(
            p,
            f,
            i,
            pc,
            i.method_site_index(),
            this,
            TerminalCall::Method,
            allow_inline_calls,
        )
    }

    /// A method call on the activation's `this` (`CallThisMethod`), its receiver read through the site's path.
    fn call_this_method_form(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        self.profile.call_source(CallSource::ThisMethod);
        let method_site = i.method_site_index();
        let path = p.method_sites[method_site].receiver_path.get();
        let this = if let Some((atom, cache)) = path {
            self.get_field_cached(p, self.frames[f].this, atom, cache)?
        } else {
            self.frames[f].this
        };
        self.finish_method_site_call(
            p,
            f,
            i,
            pc,
            method_site,
            this,
            TerminalCall::ThisMethod,
            allow_inline_calls,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_method_site_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        site: usize,
        this: Value,
        terminal: TerminalCall,
        allow_inline_calls: bool,
    ) -> Result<StepResult, JsError> {
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        if allow_inline_calls && !self.call.coroutines.active.is_empty() {
            let (callee, arguments, target) = self.resolve_method_site(p, f, site, this)?;
            if let Some(step) = self.try_coroutine_in_loop_window_call(
                p,
                f,
                i,
                pc,
                callee,
                this,
                arguments.as_slice(),
            ) {
                return step;
            }
            let value = self.call_value_with_target_from_frame(
                p,
                callee,
                this,
                arguments.as_slice(),
                target,
            )?;
            return Ok(self.call_completion(f, i, value, terminal));
        }
        let value = self.call_method_site_safe(p, f, site, this)?;
        Ok(self.call_completion(f, i, value, terminal))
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
        let v = self.construct_record_value(p, f, i, pc, args)?;
        if i.returns_from_frame() {
            return Ok(StepResult::Return(v));
        }
        self.write(f, i.result_register(), v);
        Ok(StepResult::Continue)
    }

    /// The value of a construction's callee over `args`: `super(...)` constructs the running activation's parent,
    /// any other construction its callee, with the caller's resume PC recorded first.
    fn construct_record_value(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let callee = self.read(f, i.register_b());
        if i.is_super_construct() {
            self.construct_super_value(p, callee, args)
        } else {
            self.construct_value(p, callee, args)
        }
    }
}
