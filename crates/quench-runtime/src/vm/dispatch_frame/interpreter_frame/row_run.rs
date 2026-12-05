//! The interpreter frame's row runner: a staged row steps over the frame, and the step it ends in
//! becomes the edge, completion or suspension the general loop takes.

use super::*;

impl<'a> InterpreterFrame<'a> {
    /// `operation` run on frame `frame`'s registers and locals and the VM's own answers, where it
    /// decides it (`RowRun::Declined` where it does not). `pc` is the resume PC of `instruction`,
    /// which a `Yield` takes its destination from.
    #[inline(always)]
    pub(in crate::vm) fn step_row(
        vm: *mut Vm,
        program: &'a ResidualProgram,
        frame: usize,
        pc: usize,
        allow_inline_calls: bool,
        instruction: WideInstruction,
        operation: Operation<u64, ()>,
    ) -> RowRun {
        let mut interpreted = Self::over(vm, program, frame, pc, allow_inline_calls);
        let step = crate::staged::step(
            &mut Concrete::new(std::ptr::null()),
            &mut interpreted,
            operation,
        );
        if let Some(error) = interpreted.raised.take() {
            return RowRun::Stop(Err(error));
        }
        if let Some(pushed) = interpreted.pushed.take() {
            return RowRun::Stop(Ok(pushed));
        }
        interpreted.run_of(vm, instruction, step)
    }

    /// The run a row ends in, from the step it made: its edge, the frame's completion, or the
    /// suspension the frame stashed for it. A row never suspends the lane or transfers it.
    #[inline]
    fn run_of(
        self,
        vm: *mut Vm,
        instruction: WideInstruction,
        step: Step<u64, InterpreterControl>,
    ) -> RowRun {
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
            Step::Control(InterpreterControl::Await) => {
                RowRun::Stop(Ok(StepResult::Suspend(Suspended::Await {
                    value: self.stashed,
                    destination: self.resume.expect("an await resumes into its destination"),
                })))
            }
            Step::Control(InterpreterControl::Yield) => {
                RowRun::Stop(Ok(StepResult::Suspend(Suspended::Yield {
                    value: self.stashed,
                    destination: instruction.result_register(),
                    delegated_result: None,
                })))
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
    #[inline(always)]
    pub(super) fn vm<'v>(&self) -> &'v mut Vm {
        // SAFETY: `vm` is the running VM, live for the row (`step_row`), and the row holds no other
        // reference into it while its calls run.
        unsafe { &mut *self.vm }
    }

    /// The register `register` of the file.
    #[inline(always)]
    pub(super) fn slot(&self, register: Register) -> *mut Value {
        // SAFETY: validated bytecode bounds every register by the frame's register count, which
        // sized the file this frame borrows.
        unsafe { self.registers.add(usize::from(register)) }
    }
}
