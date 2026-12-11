//! In-loop guest call helpers when executing inside an active stackful coroutine.

use super::*;
use crate::vm::MetaHook;

impl Vm {
    /// Pushes a same-realm user call onto the general loop when executing inside a coroutine
    /// so suspended frames capture without crossing Rust call frames.
    pub(in crate::vm) fn try_coroutine_in_loop_window_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Option<Result<StepResult, JsError>> {
        if self.call.coroutines.active.is_empty() || self.push_blocked(p, f) {
            return None;
        }
        if matches!(self.call_target(callee), Ok(CallTarget::User(..))) {
            return self.try_coroutine_in_loop_user_call(p, f, i, pc, callee, this, args);
        }
        let hook = self.raw_meta_hook(callee, MetaHook::Call)?;
        if !matches!(self.call_target(hook), Ok(CallTarget::User(..))) {
            return None;
        }
        let mut forwarded = smallvec::SmallVec::<[Value; 8]>::with_capacity(args.len() + 1);
        forwarded.push(callee);
        forwarded.extend_from_slice(args);
        self.try_coroutine_in_loop_user_call(p, f, i, pc, hook, Value::UNDEFINED, &forwarded)
    }

    /// Pushes a known same-program user call in-loop when executing inside an active coroutine.
    pub(in crate::vm) fn try_coroutine_in_loop_known_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        id: u32,
        env: Value,
        args: &[Value],
    ) -> Option<Result<StepResult, JsError>> {
        if self.call.coroutines.active.is_empty() || self.push_blocked(p, f) {
            return None;
        }
        let func = p.function(id as usize);
        if func.is_async || func.is_generator || func.is_class_constructor {
            return None;
        }
        self.push_in_loop_known(p, f, pc, id, env, args, i.result_register())
    }

    pub(in crate::vm) fn try_coroutine_in_loop_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        callee: Value,
        this: Value,
        args: &[Value],
    ) -> Option<Result<StepResult, JsError>> {
        if self.call.coroutines.active.is_empty() || self.push_blocked(p, f) {
            return None;
        }
        let target = self.resolve_in_loop_user_target(p, callee)?;
        let destination = i.result_register();
        self.with_call_roots(
            [callee, this].into_iter().chain(args.iter().copied()),
            |vm| vm.push_in_loop_call(p, f, pc, target, callee, this, args, destination),
        )
    }

    fn resolve_in_loop_user_target(
        &self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value)> {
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
        let retained = (program_id != self.active.program)
            .then(|| self.programs.get(program_id))
            .flatten();
        if program_id != self.active.program && retained.is_none() {
            return None;
        }
        let func = retained.as_deref().unwrap_or(p).function(id as usize);
        if func.is_async || func.is_generator || func.is_class_constructor {
            return None;
        }
        Some((program_id, id, env))
    }

    #[allow(clippy::too_many_arguments)]
    fn push_in_loop_known(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        id: u32,
        env: Value,
        arguments: &[Value],
        destination: crate::bytecode::Register,
    ) -> Option<Result<StepResult, JsError>> {
        self.frames[f].pc = pc;
        self.frames[f].pc_is_resume = true;
        let call_guard = self.push_general_user_frame(
            p,
            id,
            env,
            Value::UNDEFINED,
            arguments,
            CallContext::Internal,
        );
        Some(call_guard.map(|call_guard| StepResult::PushFrame {
            destination,
            call_guard,
            completion: CallCompletion::Value,
        }))
    }
}
