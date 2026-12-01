use super::*;

impl Lowering<'_, '_> {
    /// A slot that has held doubles, read only by Number operations: prove Number here,
    /// once, and keep the double view, so its arithmetic takes the double operation first.
    pub(super) fn prove_number_read(
        &mut self,
        state: &mut State,
        (pc, instruction): (usize, WideInstruction),
        (destination, ty): (Register, Type),
        exit: ir::Block,
    ) {
        if ty != Type::INT32
            && number_read(self.inputs.program, self.inputs.fields, instruction)
            && self
                .demand_from(pc + 1, usize::from(destination))
                .numeric_only()
        {
            self.number(state, destination, exit);
        }
    }
}
