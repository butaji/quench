//! The interpreter frame's call-out answers: the call-outs the frame answers at its site, and the
//! template objects it caches under its own frame.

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
        // A template object is the cache entry of the frame the row runs in, so it is keyed by that frame
        // rather than the VM's innermost one (`call_out` makes the step over its own frame).
        if let CallOut::Protocol {
            step:
                crate::staged::Protocol::Literal(
                    step @ (LiteralStep::CacheTemplate { .. } | LiteralStep::LoadTemplate { .. }),
                ),
            ..
        } = operation
        {
            let VarOwner::Frame(frame) = site.owner else {
                return None;
            };
            let value = template_object_value(vm, frame, step, operands.fixed[0]);
            return Some((value.to_bits(), InterpreterFact::Value));
        }
        match vm.call_out(program, site, operation, operands) {
            Ok(value) => Some((value.map_or(0, Value::to_bits), InterpreterFact::Value)),
            Err(error) => {
                self.raised = Some(error);
                None
            }
        }
    }
}
