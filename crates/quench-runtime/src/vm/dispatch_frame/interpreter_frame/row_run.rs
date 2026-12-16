//! The interpreter frame's row runner: a staged row steps over the frame, and the step it ends in
//! becomes the edge or completion the general loop takes.

use super::*;

impl<'a> InterpreterFrame<'a> {
    /// The run a row ends in, from the step it made: its edge or the frame's completion.
    /// A row never suspends the lane or transfers it.
    #[inline]
    pub(super) fn run_of(self, vm: *mut Vm, step: Step<u64, InterpreterControl>) -> RowRun {
        match step {
            Step::Value(_) => RowRun::Done(Edge::Following),
            Step::Unresolved => RowRun::Declined,
            Step::Control(InterpreterControl::Edge(Edge::Leave | Edge::Transfer)) => {
                unreachable!("the interpreter frame neither suspends the lane nor transfers it")
            }
            Step::Control(InterpreterControl::Edge(edge)) => RowRun::Done(edge),
            Step::Control(InterpreterControl::Return(value)) => {
                RowRun::Stop(Ok(StepResult::Return(value)))
            }
            Step::Control(InterpreterControl::Throw(value)) => {
                RowRun::Stop(Err(Self::thrown(vm, value)))
            }
        }
    }

    /// The error a `Throw` of `value` raises: the primitive's own, else the object's with its detail.
    fn thrown(vm: *mut Vm, value: Value) -> JsError {
        // SAFETY: the row has finished with the VM's calls; `vm` is live (`step_row`).
        let vm = unsafe { &*vm };
        vm.thrown_error(value)
    }

    /// The running VM, which the frame's calls answer through.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn vm<'v>(&self) -> &'v mut Vm {
        // SAFETY: `vm` is the running VM, live for the row (`step_row`), and the row holds no other
        // reference into it while its calls run.
        unsafe { &mut *self.vm }
    }

    /// The register `register` of the file.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn slot(&self, register: Register) -> *mut Value {
        // SAFETY: validated bytecode bounds every register by the frame's register count, which
        // sized the file this frame borrows.
        unsafe { self.registers.add(register.index()) }
    }
}
