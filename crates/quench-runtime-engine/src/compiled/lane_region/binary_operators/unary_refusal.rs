//! Whether a unary instruction takes a number row (`Lowering::unary`): the refusals it shares with no other row.

use super::*;

impl Lowering<'_, '_> {
    /// Whether a unary instruction at `pc` takes no number row: it writes `this`, or carries a result flag that
    /// no return takes, or returns where the caller's record or the completion does not take the result.
    pub(super) fn unary_refused(
        &self,
        instruction: WideInstruction,
        pc: usize,
        returns: bool,
    ) -> bool {
        instruction.writes_current_this()
            || (instruction.result_flags() != 0 && !returns)
            || (returns
                && (self.analysis.completion.numeric()
                    || !matches!(
                        self.inputs.unit.origins.get(pc),
                        Some(super::super::lane_unit::Origin::Caller(_))
                    )))
    }
}
