use super::*;

impl Lowering<'_, '_> {
    pub(in super::super) fn instruction(
        &mut self,
        state: &mut State,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        if self.flow.consumed.contains(pc) {
            return true;
        }
        self.prepare_instruction(state, pc, instruction);
        if let Some(read) = self.hoists.hoisted.get(&pc).copied() {
            self.hoisted_read(state, pc, instruction, read);
            return true;
        }
        if let Some(falls) = self.virtual_step(state, pc, instruction) {
            return falls;
        }
        if let Some(plan) = self.virtual_construct_plan(pc, instruction)
            && self.virtual_construct(state, pc, instruction, plan)
        {
            self.effects.native += 1;
            return true;
        }
        let plain = instruction.result_flags() == 0;
        let ran = match self.dispatch_instruction(state, pc, instruction, plain) {
            Step::Ran(ran) => ran,
            Step::Leave(falls) => return falls,
        };
        match ran {
            Some(falls) => {
                self.effects.native += 1;
                if falls {
                    self.conform_declared_definitions(state, pc, instruction);
                }
                falls
            }
            None => self.unlowered(state, pc, instruction, plain),
        }
    }
}
