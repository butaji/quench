//! Branch lowering: conditions fused into jumps, label targets, and the jumps that bind them.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;

impl Lowering<'_> {
    pub(in crate::wasm) fn branch_if(
        &mut self,
        relative_depth: u32,
        condition: Condition,
    ) -> Result<(), Diagnostic> {
        let target = self.branch_target(relative_depth)?;
        if target.base == target.values || target.arity == 0 {
            let jump = self.jump_on(condition, true)?;
            return self.bind_branch(target, jump);
        }
        let fallthrough = self.jump_on(condition, false)?;
        self.branch(relative_depth)?;
        self.patch_jump(fallthrough, self.code.len())
    }

    /// Pop an i32 branch condition. A comparison that the previous operator
    /// emitted only for this condition is withdrawn and becomes the jump.
    /// Its operands stay intact: they sit in locals or popped positions,
    /// which later materialization never writes.
    pub(in crate::wasm) fn pop_condition(&mut self) -> Result<Condition, Diagnostic> {
        let condition = self.pop()?;
        let Some(pc) = self.previous_producer(condition) else {
            return Ok(Condition::Value(condition));
        };
        let instruction = self.instruction(pc);
        if let Some(fused) = self.fused_comparison(instruction) {
            return Ok(fused);
        }
        if wasm_emit::is_i32_equal_zero(instruction) {
            self.code.pop();
            // `x ^ y` or `x - y` tested for zero, computed only for the test: `x == y`.
            if let Some((_, difference)) = self.fusable_last()
                && difference.register_a() == instruction.register_b()
                && !self.is_local_register(difference.register_a())
                && let Some(equal) = self.difference_test(difference, I32BinaryOperator::Equal)
            {
                return Ok(equal);
            }
            return Ok(Condition::Zero(instruction.register_b()));
        }
        Ok(Condition::Value(condition))
    }

    /// The comparison the previous operator emitted, withdrawn so the jump takes it.
    fn fused_comparison(&mut self, instruction: WideInstruction) -> Option<Condition> {
        self.jump_comparison(instruction)
            .or_else(|| self.difference_test(instruction, I32BinaryOperator::NotEqual))
    }

    /// A register or immediate comparison with a fused jump form.
    fn jump_comparison(&mut self, instruction: WideInstruction) -> Option<Condition> {
        if let Some(comparison) = wasm_emit::register_operator(instruction)
            && wasm_emit::has_jump(comparison)
        {
            self.code.pop();
            return Some(Condition::Comparison(
                comparison,
                instruction.register_b(),
                instruction.register_c(),
            ));
        }
        if let Some(comparison) = wasm_emit::immediate_operator(instruction)
            && wasm_emit::has_immediate_jump(comparison)
            && let Ok(constant) = i16::try_from(instruction.imm() as i32)
        {
            self.code.pop();
            return Some(Condition::ConstantComparison(
                comparison,
                instruction.register_b(),
                constant,
            ));
        }
        None
    }

    /// `x ^ y` and `x - y` are nonzero exactly when `x != y`, so a test of either is the
    /// comparison `comparison` on its operands.
    fn difference_test(
        &mut self,
        instruction: WideInstruction,
        comparison: I32BinaryOperator,
    ) -> Option<Condition> {
        if matches!(
            wasm_emit::register_operator(instruction),
            Some(I32BinaryOperator::Xor | I32BinaryOperator::Subtract)
        ) {
            self.code.pop();
            return Some(Condition::Comparison(
                comparison,
                instruction.register_b(),
                instruction.register_c(),
            ));
        }
        if matches!(
            wasm_emit::immediate_operator(instruction),
            Some(I32BinaryOperator::Xor | I32BinaryOperator::Subtract)
        ) && let Ok(constant) = i16::try_from(instruction.imm() as i32)
        {
            self.code.pop();
            return Some(Condition::ConstantComparison(
                comparison,
                instruction.register_b(),
                constant,
            ));
        }
        None
    }

    /// Emit a jump taken when `condition` holds (`when`) or fails.
    pub(in crate::wasm) fn jump_on(
        &mut self,
        condition: Condition,
        when: bool,
    ) -> Result<usize, Diagnostic> {
        let pc = self.code.len();
        if let Condition::Value(value) = condition
            && when
            && let Some((step, source, addend)) = self.take_counter_step(value)
        {
            self.emit_emission(wasm_emit::add_immediate_jump_if_nonzero(
                value, source, addend,
            ))?;
            return Ok(step);
        }
        self.emit_jump(condition, when)?;
        Ok(pc)
    }

    /// The jump instruction that `condition` selects when it holds (`when`) or fails.
    fn emit_jump(&mut self, condition: Condition, when: bool) -> Result<(), Diagnostic> {
        let emission = match condition {
            Condition::Comparison(comparison, left, right) => {
                wasm_emit::compare_and_jump(oriented_comparison(comparison, when), left, right)
            }
            Condition::ConstantComparison(comparison, left, constant) => {
                wasm_emit::compare_immediate_and_jump(
                    oriented_comparison(comparison, when),
                    left,
                    constant as u16,
                )
            }
            Condition::Zero(value) if when => wasm_emit::jump_if_zero_i32(value),
            Condition::Zero(value) => wasm_emit::jump_if_nonzero_i32(value),
            Condition::Value(value) if when => wasm_emit::jump_if_nonzero_i32(value),
            Condition::Value(value) => wasm_emit::jump_if_zero_i32(value),
        };
        self.emit_emission(emission)
    }

    /// A counted loop's step `value = source ± k`, emitted last, that the
    /// branch on `value` can absorb: its position, source and addend.
    fn take_counter_step(&mut self, value: Register) -> Option<(usize, Register, u16)> {
        let (pc, step) = self.fusable_last()?;
        if step.register_a() != value {
            return None;
        }
        let addend = if wasm_emit::is_immediate_of(step, I32BinaryOperator::Add) {
            step.imm() as i32
        } else if wasm_emit::is_immediate_of(step, I32BinaryOperator::Subtract) {
            (step.imm() as i32).checked_neg()?
        } else {
            return None;
        };
        let addend = i16::try_from(addend).ok()?;
        self.code.pop();
        Some((pc, step.register_b(), addend as u16))
    }

    fn branch_target(&self, relative_depth: u32) -> Result<BranchTarget, Diagnostic> {
        // The decode-time validator checks that the label exists.
        let distance = usize::try_from(relative_depth).expect("validated: branch label") + 1;
        let index = self
            .controls
            .len()
            .checked_sub(distance)
            .expect("validated: branch label");
        let control = &self.controls[index];
        let (base, arity, head) = match control.kind {
            Kind::Loop { head } => (control.base, control.params, Some(head)),
            _ => (control.base, control.results, None),
        };
        let values = self
            .depth
            .checked_sub(arity)
            .filter(|values| *values >= self.control_base().raw())
            .ok_or_else(|| self.control_error(WasmUnsupported::MissingBranchValues))?;
        Ok(BranchTarget {
            index,
            base,
            arity,
            head,
            values: Register::from_raw(values),
        })
    }

    /// Point a jump at its label: a loop head now, a block end when it closes.
    fn bind_branch(&mut self, target: BranchTarget, jump: usize) -> Result<(), Diagnostic> {
        if let Some(head) = target.head {
            self.patch_jump(jump, head)
        } else {
            self.controls[target.index].exits.push(jump);
            Ok(())
        }
    }

    /// One `Jump` entry per case and a final default entry follow the table.
    /// An entry whose label needs value moves jumps to a pad after the
    /// entries that moves them and branches.
    pub(super) fn branch_table(
        &mut self,
        index: Register,
        targets: &wasmparser::BrTable<'_>,
    ) -> Result<(), Diagnostic> {
        let labels = targets
            .targets()
            .chain(std::iter::once(Ok(targets.default())))
            .collect::<Result<Vec<u32>, _>>()
            .map_err(|e| Diagnostic::unsupported(self.name, WasmUnsupported::Foreign(e.to_string())))?;
        let cases = u32::try_from(labels.len() - 1)
            .map_err(|_| self.control_error(WasmUnsupported::BranchTableTooLarge))?;
        self.emit_emission(wasm_emit::branch_table(index, cases))?;
        let entries = labels
            .iter()
            .map(|_| self.jump())
            .collect::<Result<Vec<usize>, _>>()?;
        for (entry, label) in entries.into_iter().zip(labels) {
            let target = self.branch_target(label)?;
            if target.base == target.values || target.arity == 0 {
                self.bind_branch(target, entry)?;
            } else {
                self.patch_jump(entry, self.code.len())?;
                self.branch(label)?;
            }
        }
        Ok(())
    }

    pub(super) fn branch(&mut self, relative_depth: u32) -> Result<(), Diagnostic> {
        let target = self.branch_target(relative_depth)?;
        // Destinations are below sources, so ascending moves preserve overlap.
        for offset in 0..target.arity {
            if target.base != target.values {
                self.emit_emission(wasm_emit::move_register(
                    target.base.offset(offset),
                    target.values.offset(offset),
                ))?;
            }
        }
        let jump = self.jump()?;
        self.bind_branch(target, jump)
    }
}

/// The comparison a jump taken when the condition is `when` evaluates: `comparison` itself, or
/// its negation when the jump is taken on failure.
fn oriented_comparison(comparison: I32BinaryOperator, when: bool) -> I32BinaryOperator {
    if when {
        comparison
    } else {
        comparison
            .negated_comparison()
            .expect("fusable comparison has a negation")
    }
}
