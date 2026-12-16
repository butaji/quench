//! The interpreter frame's call-family, global, element and property answers.

use super::*;
use crate::staged::Arenas;

impl crate::staged::GlobalFrame<Concrete<Arenas>> for InterpreterFrame<'_> {}

impl crate::staged::EnvironmentFrame<Concrete<Arenas>> for InterpreterFrame<'_> {}

impl crate::staged::CallFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    const CALL_FORMS: crate::staged::plan::CallForms = crate::staged::plan::CallForms::Helper;

    /// The call's general form, run by the VM on the running activation (`Vm::call_form_step`). Its
    /// completion is a result the frame defines (`Step::Value`, the row's edge follows), or the step
    /// the call ends in (`pushed`, the activation or tail call the run stops on, or a return); a raise
    /// is stashed for the runner.
    /// The call's run-time activation (`Vm::user_call_activation`, the staged activation row): the run
    /// stops on the activation it made (`pushed`), and the control is the edge the caller resumes past.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn call_activate(
        &mut self,
        _: &mut Concrete<Arenas>,
        _: &crate::staged::Invocation,
    ) -> Option<InterpreterControl> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        if !self.allow_inline_calls {
            return None;
        }
        let (program, instruction, pc) = (self.program, self.instruction, self.site.resume);
        let made = self
            .vm()
            .user_call_activation(program, frame, instruction, pc)?;
        self.ended(made);
        Some(InterpreterControl::Edge(Edge::Following))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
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

impl InterpreterFrame<'_> {
    /// The step a call the VM made ends in: the activation it pushed, which the run stops on
    /// (`pushed`), or the error it raised, stashed for the runner (`raised`).
    fn ended(&mut self, made: Result<StepResult, JsError>) {
        match made {
            Ok(result) => self.pushed = Some(result),
            Err(error) => self.raised = Some(error),
        }
    }
}

impl crate::staged::PropertyFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    type Plans = crate::staged::NoPlans;

    fn plans(&self) -> crate::staged::NoPlans {
        crate::staged::NoPlans
    }
}
