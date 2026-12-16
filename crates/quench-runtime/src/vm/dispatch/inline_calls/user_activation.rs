//! The interpreter's primitives of a call's run-time activation, run by the staged activation row
//! (`staged::runtime_activation::step_call_activation_of`): an ordinary call of a same-realm user
//! function entered as the dispatch loop's next activation, an async one as its job, a forwarded
//! one through its forwarding.

use super::*;
use crate::staged::Arenas;
use crate::staged::Concrete;
use crate::staged::runtime_activation::{ActivationEntry, CallActivation, step_call_activation_of};

/// The call record `i` of frame `f` at resume PC `pc`, and its callee once read.
struct UserActivation<'a> {
    vm: &'a mut Vm,
    p: &'a ResidualProgram,
    f: usize,
    i: WideInstruction,
    pc: usize,
    callee: Value,
}

impl CallActivation<Concrete<Arenas>> for UserActivation<'_> {
    type Target = (ProgramId, u32, Value);
    type Out = Result<StepResult, JsError>;

    /// A plain or array-spread call with no direct eval (its callee is not the eval intrinsic, and
    /// neither eval mode is set before it, so the frame push leaves both untouched), from a frame
    /// that may push. A sloppy call that falls into a return of its result is admitted like any
    /// other; its caller then returns the callee's completion (`PendingGeneralCall::returns`).
    fn admits(&mut self, _: &mut Concrete<Arenas>) -> bool {
        crate::staged::calls_ordinary(self.i.op())
            && !self.i.direct_eval()
            && !self.vm.inline_call_blocked(self.p, self.f, self.i)
    }

    /// The callee's in-loop entry: an ordinary body, else the settling attempt (which declines a
    /// callee the loop does not push), else none.
    fn entry(&mut self, _: &mut Concrete<Arenas>) -> ActivationEntry<Self::Target> {
        self.callee = self.vm.read(self.f, self.i.register_b());
        match self.vm.in_loop_call_entry(self.p, self.callee) {
            Some(entry) => {
                let target = (entry.program, entry.function, entry.env);
                if entry.push == super::super::super::InLoopPush::Body {
                    ActivationEntry::Body(target)
                } else {
                    ActivationEntry::Settles(target)
                }
            }
            None => ActivationEntry::Unentered,
        }
    }

    /// The frame push of the body. A `CallArray`'s already materialized argument array is copied
    /// before the push, as `Vm::step` copies it: the caller resumes past the array's register, so the
    /// copied values are rooted through the callee's setup. Collection runs only at back edges, tail
    /// calls and explicit host safepoints, none of which can run while a frame is pushed; afterwards
    /// the new frame roots the callee, receiver and arguments.
    fn push(&mut self, _: &mut Concrete<Arenas>, target: Self::Target) -> Option<Self::Out> {
        let array_arguments = match self.vm.call_array_values(self.f, self.i) {
            Ok(arguments) => arguments,
            Err(error) => return Some(Err(error)),
        };
        let (p, f, i, pc, callee) = (self.p, self.f, self.i, self.pc, self.callee);
        self.vm
            .push_in_loop_user_entry(p, f, i, pc, target, callee, array_arguments)
    }

    fn settle(&mut self, _: &mut Concrete<Arenas>, target: Self::Target) -> Option<Self::Out> {
        let (p, f, i, pc, callee) = (self.p, self.f, self.i, self.pc, self.callee);
        self.vm.try_settling_entry(p, f, i, pc, callee, target)
    }

    fn forward(&mut self, _: &mut Concrete<Arenas>) -> Option<Self::Out> {
        let (p, f, i, pc, callee) = (self.p, self.f, self.i, self.pc, self.callee);
        self.vm.try_forwarded_user_call(p, f, i, pc, callee)
    }
}

impl Vm {
    /// The run-time activation of the call record `i` of frame `f` at resume PC `pc`: the staged
    /// activation row over the interpreter's primitives; `None` leaves the call to the VM's call.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn user_call_activation(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        let mut stage = self.heap_reads().reading_stage();
        let mut activation = UserActivation {
            vm: self,
            p,
            f,
            i,
            pc,
            callee: Value::UNDEFINED,
        };
        step_call_activation_of(&mut stage, &mut activation)
    }
}
