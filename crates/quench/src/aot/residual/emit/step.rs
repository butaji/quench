//! Instruction lowering: one instruction's row, its hand-written arms, and the jumps the kinds decide.
use super::super::kinds::Val;
use super::super::ops;
use super::Emitter;
use super::Held;
use quench_layers::engine::closed_code as code;
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::meaning;

impl<'a, 'f> Emitter<'a, 'f> {
    /// Counts `instruction` as lowered by a hand-written arm (`Provenance`).
    fn hand(&mut self, instruction: WideInstruction) {
        *self
            .provenance
            .hand
            .entry(Op::NAMES[instruction.op() as usize])
            .or_default() += 1;
    }

    pub(in crate::aot::residual) fn instruction(&mut self, pc: usize) -> Result<(), String> {
        self.at = pc;
        self.vars.at = pc;
        self.vars.steps = self.step_reads(pc);
        let mut state = self.state(pc)?;
        let (instruction, returning) = self.code[pc].split_return();
        if self.module.analysis.facts.restarts {
            self.present_operands(&mut state, instruction);
        }
        if let Some(handler) = self.handler(pc) {
            self.own_fault(pc, &state, instruction, handler)?;
        }
        if let Some(only) = self.decided(pc, instruction) {
            self.provenance.folded += 1;
            return self.jump(pc, only);
        }
        self.lower(pc, state, (instruction, returning))
    }

    /// Lowers an instruction no fold decided: a trap, a jump the kinds decide, a row that tests or steps it, else its value.
    fn lower(
        &mut self,
        pc: usize,
        mut state: Vec<Val>,
        (instruction, returning): (WideInstruction, bool),
    ) -> Result<(), String> {
        if ops::traps(&self.context(), &state, instruction) {
            self.trap();
            self.hand(instruction);
            return Ok(());
        }
        if self.unreached(&state, instruction) {
            self.trap();
            self.provenance.folded += 1;
            return Ok(());
        }
        if self.kind_jump(pc, &state, instruction)? {
            self.hand(instruction);
            return Ok(());
        }
        self.assume(&mut state, instruction)?;
        if self.tested(pc, &state, (instruction, returning))? {
            return Ok(());
        }
        if self.step(pc, &state, instruction, returning)? {
            self.provenance.row += 1;
            return Ok(());
        }
        self.lower_value(pc, &state, instruction, returning)
    }

    /// Lowers an instruction no row took: its value, defined in its result's slot or returned (`ret`), then on to the next.
    fn lower_value(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
        returning: bool,
    ) -> Result<(), String> {
        let emitted = self.b.func.dfg.num_insts();
        if meaning::is_jump_binary_false(instruction) {
            return Err("a comparison its row leaves".into());
        }
        let value = self
            .value(state, instruction)
            .map_err(|reason| format!("{reason} ({})", self.site(pc)))?;
        // A value the build knows whole (a closure, a host name, a string) emits nothing: a Static fold.
        match (value, self.b.func.dfg.num_insts() == emitted) {
            (Held::Known, true) => self.provenance.folded += 1,
            _ => self.hand(instruction),
        }
        if let Some(result) = instruction.defined_register() {
            let after = self.after(pc)?;
            let result = usize::from(result);
            if returning {
                return self.ret(value, &after[result]);
            }
            self.write(result, &after[result], value);
        }
        self.jump(pc, pc + 1)
    }

    /// A jump on a comparison the kinds of its operands answer by a value test rather than a row: an equality of two
    /// strings (`ops::string_equality`), their string values compared by the support's row; a loose test of an
    /// int32-or-absent value against `null` (`ops::absence_test`), whether its word holds an int32. The jump is taken
    /// where the comparison is false. Whether the instruction was one.
    fn kind_jump(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        if !meaning::is_jump_binary_false(instruction) {
            return Ok(false);
        }
        let operator = instruction.binary_operator_field();
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        let operands = ((left, &left_kind), (right, &right_kind));
        let Some((asked, answer)) = self.value_test(operator, operands)? else {
            return Ok(false);
        };
        let (on, taken) = (self.b.create_block(), self.b.create_block());
        code::branch_on_answer(self.b, asked, answer, on, taken);
        self.b.switch_to_block(taken);
        self.jump(pc, instruction.jump_target() as usize)?;
        self.b.switch_to_block(on);
        self.jump(pc, pc + 1)?;
        Ok(true)
    }
}
