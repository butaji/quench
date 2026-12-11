use super::*;

impl Builder<'_> {
    /// Add the instruction at `pc`; `None` ends the run before it, having added nothing.
    pub(in super::super) fn add(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        admitted: Admitted,
    ) -> Option<()> {
        let (a, b, c) = (instruction.a(), instruction.b(), instruction.c());
        if !self.admits(admitted, a, b, c) {
            return None;
        }
        match admitted {
            Admitted::Simd { kernel, lane, row } => self.add_simd(pc, a, b, c, kernel, lane, row),
            Admitted::Shuffle { row } => self.add_shuffle(pc, a, b, c, row),
            Admitted::Move { row } => self.add_move(pc, a, b, row),
            Admitted::Constant(value) => {
                self.write(a, false, Some(value));
                self.pending |= RegisterSet::bit(usize::from(a));
            }
            Admitted::VectorConstant(bits) => {
                self.steps.push(Step::VectorConstant { a, bits });
                self.write(a, true, None);
            }
            Admitted::I32 {
                operator,
                immediate,
                row,
            } => self.add_i32(pc, a, b, c, operator, immediate, row),
            Admitted::Address { row } => self.add_address(pc, b, a, row),
            Admitted::Load => self.add_load(pc, a, c),
            Admitted::Store => self.add_store(pc, a, c),
        }
        Some(())
    }
}
