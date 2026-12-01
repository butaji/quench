//! The argument a call's window register holds, as the loop's moves and constants give it.

use super::*;

impl Lowering<'_, '_> {
    /// The register a move in the loop `header..=end` copies into the argument, unless the loop writes
    /// that register: its source.
    pub(super) fn moved_argument(
        &self,
        header: usize,
        end: usize,
        instruction: WideInstruction,
    ) -> Option<ScalarArgument> {
        let Some(quench_runtime::staged::Operation::<(), ()>::Move { source, .. }) =
            quench_runtime::staged::Operation::decode(
                instruction,
                quench_runtime::staged::DecodeContext::EMPTY,
            )
        else {
            return None;
        };
        (header..=end)
            .all(|at| {
                !self.inputs.unit.instructions[at]
                    .written_registers()
                    .any(|written| written == source)
            })
            .then_some(ScalarArgument::Register(source))
    }
}
