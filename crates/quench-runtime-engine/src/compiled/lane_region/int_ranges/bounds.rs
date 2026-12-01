use super::*;

impl Lowering<'_, '_> {
    /// The register a relation jump at `instruction` orders against an int32 counter, where no int32
    /// proves it at the point (a Number or tagged bound): its loop's entry may prove it int32 once
    /// (`Lowering::hoist_bounds`), so the comparison is an int32 one in the loop.
    pub(in super::super) fn int_bound(
        &self,
        instruction: WideInstruction,
        point: &Point,
    ) -> Option<Register> {
        use quench_runtime::staged::{Comparison, Operation};
        let Some(Operation::<(), ()>::CompareJump {
            comparison: Comparison::Relation { .. },
            left,
            right,
            ..
        }) = Operation::decode(instruction, quench_runtime::staged::DecodeContext::EMPTY)
        else {
            return None;
        };
        let int32 = |register: Register| {
            point
                .int_range(register)
                .is_some_and(|range| range.fits_int32())
        };
        let int = |operand: Operand| {
            operand
                .register_index()
                .map_or_else(|| self.int32_constant(operand).is_some(), int32)
        };
        let bound = |operand: Operand, counter: Operand| {
            operand
                .register_index()
                .filter(|&register| !int32(register) && int(counter))
        };
        bound(left, right).or_else(|| bound(right, left))
    }
}
