//! The interpreter frame's call-family, global, element and property answers.

use super::*;

impl crate::staged::GlobalFrame<Concrete> for InterpreterFrame<'_> {}

impl crate::staged::EnvironmentFrame<Concrete> for InterpreterFrame<'_> {}

impl crate::staged::CallFrame<Concrete> for InterpreterFrame<'_> {
    /// The call's general form, run by the VM on the running activation (`Vm::call_form_step`). Its
    /// completion is a result the frame defines (`Step::Value`, the row's edge follows), or the step
    /// the call ends in (`pushed`, the activation or tail call the run stops on, or a return); a raise
    /// is stashed for the runner.
    #[inline(always)]
    fn call_general(
        &mut self,
        form: CallForm,
        instruction: WideInstruction,
        pc: usize,
    ) -> Option<Step<u64, InterpreterControl>> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        let (program, allow) = (self.program, self.allow_inline_calls);
        match self
            .vm()
            .call_form_step(program, frame, form, instruction, pc, allow)
        {
            Ok(StepResult::Continue) => Some(Step::Value(0)),
            Ok(result) => {
                self.pushed = Some(result);
                Some(Step::Value(0))
            }
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }
}

impl crate::staged::ElementFrame<Concrete> for InterpreterFrame<'_> {}

impl crate::staged::PropertyFrame<Concrete> for InterpreterFrame<'_> {
    type Plans = crate::staged::NoPlans;

    fn plans(&self) -> crate::staged::NoPlans {
        crate::staged::NoPlans
    }
}
