//! Vm dispatch: loop pushes.

use super::*;
use crate::vm::dispatch_frame::{FrameHandle, Live};

impl Vm {
    /// Pushes `callee`, resolved by `in_loop_call_target` to `(program, function, env)`, as
    /// the caller `f`'s next in-loop activation. A callee of another program is activated in
    /// its program, which the loop executes from the push (`StepResult::PushFrame`) until the
    /// return restores the caller's.
    #[allow(clippy::too_many_arguments)]
    pub fn push_in_loop_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        target: (ProgramId, u32, Value),
        callee: Value,
        this: Value,
        arguments: &[Value],
        destination: crate::bytecode::Register,
    ) -> Option<Result<StepResult, JsError>> {
        self.push_in_loop_activation(
            p,
            f,
            pc,
            target,
            callee,
            this,
            arguments,
            destination,
            CallCompletion::Value,
        )
    }

    /// `push_in_loop_call` completing as `completion`: a construction's (`Constructor`) is
    /// pushed with its target bound (`construct_target`), as [[Construct]] enters its body.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::vm) fn push_in_loop_activation(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        (program, id, env): (ProgramId, u32, Value),
        callee: Value,
        this: Value,
        arguments: &[Value],
        destination: crate::bytecode::Register,
        completion: CallCompletion,
    ) -> Option<Result<StepResult, JsError>> {
        let new_target = matches!(
            completion,
            CallCompletion::Constructor(_) | CallCompletion::DerivedConstructor
        )
        .then_some(callee);
        self.push_in_loop_construction(
            p,
            f,
            pc,
            (program, id, env),
            (callee, new_target),
            this,
            arguments,
            destination,
            completion,
        )
    }

    /// `push_in_loop_activation` with [[Construct]]'s `new.target` given: `Some` binds the
    /// construction target (`construct_target`) for the callee's activation to take, as a
    /// `super(...)` pushed in place passes its constructor's `new.target` to the parent's
    /// (`try_inline_super_construct`).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::vm) fn push_in_loop_construction(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        (program, id, env): (ProgramId, u32, Value),
        (callee, new_target): (Value, Option<Value>),
        this: Value,
        arguments: &[Value],
        destination: crate::bytecode::Register,
        completion: CallCompletion,
    ) -> Option<Result<StepResult, JsError>> {
        let caller_program = self.active.program;
        let callee_residual = if program == caller_program {
            None
        } else {
            Some(self.programs.get(program)?)
        };
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        if callee_residual.is_some() {
            self.set_active_program(program);
        }
        let pushed = self.with_construction_target(new_target, callee, |vm| {
            vm.push_general_user_frame(
                callee_residual.as_deref().unwrap_or(p),
                id,
                env,
                this,
                arguments,
                CallOrigin::user_function(id, callee),
            )
        });
        self.finish_in_loop_push(caller_program, pushed, destination, completion)
    }

    /// Binds `new_target`'s construction target while `push` pushes the callee's frame; a call (`None`) leaves the
    /// target as it is. The push consumes the target in the activation (`take_construction_target`) before any
    /// guest code or cached lane call can run, so no cached call can see it pending: the window needs no call
    /// refusal (`refresh_call_refusal`), whose start retires every resolved call link.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn with_construction_target<T>(
        &mut self,
        new_target: Option<Value>,
        callee: Value,
        push: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let Some(new_target) = new_target else {
            return push(self);
        };
        self.call.construct_target = Some(ConstructionTarget { callee, new_target });
        let pushed = push(self);
        self.set_construct_target(None);
        pushed
    }

    /// The result of an in-loop push: a refused activation restores the caller's program `caller_program`, and a
    /// pushed one yields its `StepResult::PushFrame`.
    fn finish_in_loop_push(
        &mut self,
        caller_program: ProgramId,
        pushed: Result<(FrameHandle<Live>, crate::stack::GuestCallGuard), JsError>,
        destination: crate::bytecode::Register,
        completion: CallCompletion,
    ) -> Option<Result<StepResult, JsError>> {
        if pushed.is_err() {
            self.set_active_program(caller_program);
        }
        Some(pushed.map(|(callee, call_guard)| StepResult::PushFrame {
            destination,
            callee,
            call_guard,
            completion,
        }))
    }
}
