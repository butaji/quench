//! The callees a loop's kept constructions build by, which its entry tests once.

use super::*;

impl Lowering<'_, '_> {
    /// The distinct callees the constructions the loop `header..=end` makes by their plans, in order.
    pub(super) fn construct_callees(
        &self,
        header: usize,
        end: usize,
    ) -> smallvec::SmallVec<[PlanCallee; 2]> {
        let mut callees = smallvec::SmallVec::<[PlanCallee; 2]>::new();
        for pc in header..=end {
            let Some(plan) = self.virtual_construct_plan(pc, self.inputs.unit.instructions[pc])
            else {
                continue;
            };
            if !callees.contains(&plan.callee) {
                callees.push(plan.callee);
            }
        }
        callees
    }

    /// Whether a get-field at `pc` keeps the constructions ready: its base is a kept receiver whose
    /// read the loop leaves alone.
    pub(super) fn get_field_keeps_ready(
        &self,
        state: &State,
        pc: usize,
        instruction: WideInstruction,
    ) -> bool {
        self.field_base(pc, instruction)
            .and_then(|base| base.register_index())
            .is_some_and(|base| {
                state.virtuals.iter().any(|kept| {
                    kept.register == base
                        && self.is_live(pc, kept.register)
                        && self.virtual_reads(instruction, kept)
                })
            })
    }

    /// The variable a loop's construction readiness of `callee` is held in: the one an enclosing loop
    /// already declared, else a new one.
    pub(super) fn ready_variable(&mut self, callee: PlanCallee) -> Variable {
        match self
            .hoists
            .construct_ready
            .iter()
            .find(|ready| ready.callee == callee)
        {
            Some(ready) => ready.variable,
            None => self.builder.declare_var(types::I64),
        }
    }

    /// The state an allocation leaves: its proofs of layouts and globals are gone, the property arena may
    /// have moved, and no construction is ready, since the allocation may make a collection due.
    pub(super) fn forget_after_allocation(&mut self, state: &mut State) {
        state.proofs.layouts.clear();
        state.proofs.global = None;
        self.reload_property_arena_if_entered();
        self.unready_constructions();
    }
}

/// Whether an instruction only moves, loads, does nothing or jumps, and so keeps every construction ready.
// HAND-WRITTEN [Meaning Jump; Meaning LoadConst; Meaning Move; Meaning Nop]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn passes_through(instruction: WideInstruction) -> bool {
    use quench_runtime::staged::meaning::{Meaning, means};
    [
        Meaning::Move,
        Meaning::LoadConst,
        Meaning::Nop,
        Meaning::Jump,
    ]
    .into_iter()
    .any(|meaning| means(instruction, meaning))
}
