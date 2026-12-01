use super::*;

impl Lowering<'_, '_> {
    /// The plain `LoadConst` of the constant its instruction names, which leaves when the program has no such constant.
    pub(super) fn load_constant_step(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> Step {
        let Some(constant) = self
            .inputs
            .program
            .constants
            .get(instruction.constant_index())
        else {
            return Step::Leave(false);
        };
        Step::Ran(self.load_constant(state, pc, instruction, constant))
    }
}
