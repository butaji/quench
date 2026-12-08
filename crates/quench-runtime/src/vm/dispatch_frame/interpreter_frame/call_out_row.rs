//! The interpreter frame's VM answers at its site: the call-outs it answers, the string case table
//! it reads, and the template objects it caches under its own frame.

use super::call_out_steps::{answered_by_frame, read_call_out_operands, template_object_value};
use super::*;

impl InterpreterFrame<'_> {
    /// The VM's operation for a call-out the frame answers (`answered_by_frame`) at the frame's site:
    /// its operands are read from the frame, and a raise is stashed for the runner.
    #[inline]
    pub(super) fn call_out_row(&mut self, operation: CallOut) -> Option<(u64, InterpreterFact)> {
        if !answered_by_frame(&operation) {
            return None;
        }
        let (program, site) = (self.program, self.site);
        let vm = self.vm();
        let (operands, failure) = read_call_out_operands(vm, program, site, &operation);
        if let Some(error) = failure {
            self.raised = Some(error);
            return None;
        }
        match vm.call_out(program, site, operation, operands) {
            Ok(value) => Some((value.map_or(0, Value::to_bits), InterpreterFact::Value)),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }

    /// The protocol steps the frame answers at its site: the async iterator, by the VM's step, and the
    /// template objects. Any other step is left to the VM's own call path.
    #[inline]
    pub(super) fn protocol_row(
        &mut self,
        stage: &mut Concrete,
        step: Protocol,
        [first, second]: [Option<Register>; 2],
    ) -> Option<(u64, InterpreterFact)> {
        let (program, site) = (self.program, self.site);
        let first = first.map(|register| Value::from_bits(self.read(stage, register)));
        let value = match step {
            // A template object is the cache entry of the frame the row runs in, so it is keyed by that frame
            // rather than the VM's innermost one.
            Protocol::Literal(
                step @ (LiteralStep::CacheTemplate { .. } | LiteralStep::LoadTemplate { .. }),
            ) => {
                let VarOwner::Frame(frame) = site.owner else {
                    return None;
                };
                Ok(Some(template_object_value(self.vm(), frame, step, first)))
            }
            Protocol::Value(ValueStep::GetAsyncIterator) => {
                let second = second.map(|register| Value::from_bits(self.read(stage, register)));
                self.vm().protocol_step(program, site, step, first, second)
            }
            _ => return None,
        };
        self.answered(value)
    }

    /// The answer of a VM step: the word it defines, a placeholder where it defines none. A raise is
    /// stashed for the runner.
    #[inline]
    pub(super) fn answered(
        &mut self,
        value: Result<Option<Value>, JsError>,
    ) -> Option<(u64, InterpreterFact)> {
        crate::vm::call_out::stash_raise(&mut self.raised, value)
            .map(|value| (value.map_or(0, Value::to_bits), InterpreterFact::Value))
    }

    /// The index of the case `value` selects among the `count` program constants from `start` of the
    /// frame's program (`Vm::string_case_index`); constants outside the program raise.
    #[inline]
    pub(super) fn case_index_of(
        &mut self,
        value: Value,
        start: u32,
        count: u16,
    ) -> Option<(u64, InterpreterFact)> {
        let VarOwner::Frame(frame) = self.site.owner else {
            return None;
        };
        let vm = self.vm();
        let start = start as usize;
        let cases = vm
            .programs
            .constants(vm.frames[frame].program)
            .get(start..start + usize::from(count));
        let Some(cases) = cases else {
            self.raised = Some(JsError::validation(
                "switch cases are outside program".into(),
            ));
            return None;
        };
        let index = vm.string_case_index(value, cases);
        Some((
            Value::integer(index as i32).to_bits(),
            InterpreterFact::Value,
        ))
    }
}
