//! Instruction lowering: one instruction's row, or a fold the kinds decide; nothing else lowers an instruction.
use super::super::kinds::Val;
use super::super::ops;
use super::Emitter;
use super::Held;
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::meaning;

impl<'a, 'f> Emitter<'a, 'f> {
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
            return Err(format!(
                "a fault the kinds prove, which no row lowers ({})",
                self.site(pc)
            ));
        }
        if self.unreached(&state, instruction) {
            self.trap();
            self.provenance.folded += 1;
            return Ok(());
        }
        self.assume(&mut state, instruction)?;
        if self.tested(pc, &state, (instruction, returning))? {
            return Ok(());
        }
        // A `Return` of no values, which the staged row leaves to the general return, settles the count of values
        // only a row that takes extra returns reads, which the residual declines (`builtins::host_call`): it returns
        // its register, `undefined`.
        if instruction.returns_no_values() {
            return self.returned(&state, instruction.register_a());
        }
        if self.step(pc, &state, instruction, returning)? {
            self.provenance.row += 1;
            return Ok(());
        }
        self.lower_value(pc, instruction, returning)
    }

    /// Lowers an instruction no row took: its value, defined in its result's slot or returned (`ret`), then on to the next.
    fn lower_value(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        returning: bool,
    ) -> Result<(), String> {
        let emitted = self.b.func.dfg.num_insts();
        if meaning::is_jump_binary_false(instruction) {
            return Err("a comparison its row leaves".into());
        }
        let value = self
            .value(instruction)
            .map_err(|reason| format!("{reason} ({})", self.site(pc)))?;
        // A value the build knows whole (a closure, a host name, a string) emits nothing: a Static fold.
        // Anything else would be a hand-written lowering beside the rows, which the projection has none of.
        if !matches!(value, Held::Known) || self.b.func.dfg.num_insts() != emitted {
            return Err(format!(
                "{} has no row ({})",
                Op::NAMES[instruction.op() as usize],
                self.site(pc)
            ));
        }
        self.provenance.folded += 1;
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
}
