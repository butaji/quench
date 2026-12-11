//! The values of instructions the staged decoder has no operation for, read by their opcode.
use super::*;

impl<'a> Graph<'a> {
    /// The value of an instruction the staged decoder has no operation for, by its opcode.
    pub(super) fn by_opcode(
        &mut self,
        instruction: WideInstruction,
        file: &[Sym],
    ) -> Result<Option<Sym>, ()> {
        let op = instruction.op();
        let value = if quench_runtime::staged::loads_constant(op) {
            self.constants.get(instruction.constant_index()).and_then(|v| {
                if let Some(n) = v.as_number() {
                    Some(Sym::Const(n))
                } else if !v.is_heap() && !v.is_internal_marker() {
                    Some(Sym::ConstBits(v.to_bits()))
                } else {
                    None
                }
            })
        } else if quench_runtime::staged::computes_arithmetic(op) {
            self.binary(instruction, file)
        } else if quench_runtime::staged::does_nothing(op) {
            return Ok(None);
        } else {
            None
        };
        value.map(Some).ok_or(())
    }
}
