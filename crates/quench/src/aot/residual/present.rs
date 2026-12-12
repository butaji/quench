//! The check an arithmetic row's int32-or-hole operand takes where the run has an exact fallback
//! (`ops::checked_present`): proved once where the row reads it, the operand is its int32 from there on.
use super::emit::{Emitter, Held};
use super::kinds::{RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::ops;
use oxc_ast::ast::BinaryOperator as B;
use quench_layers::engine::closed_code as code;
use quench_runtime::bytecode::{Operand, OperandKind, WideInstruction};
use quench_runtime::staged::{meaning, meaning_facts};

impl Emitter<'_, '_> {
    /// Holds each register operand that an arithmetic `instruction` or an update reads as an int32 by
    /// `ops::checked_present` as that int32 in `state`, its word checked present: a hole restarts the run as the
    /// engine's.
    pub(super) fn present_operands(&mut self, state: &mut [Val], instruction: WideInstruction) {
        let (operator, operands) = match () {
            _ if ops::arithmetic(instruction) => (
                instruction.binary_operator(),
                [instruction.operand_b(), instruction.operand_c()].map(Some),
            ),
            _ if instruction.op().stores_element() => {
                return self.held_element_store(state, instruction);
            }
            _ if let Some(source) =
                meaning_facts::inc_dec_source(meaning::performed(instruction).as_ref()) =>
            {
                (B::Addition as u32, [Some(Operand::register(source)), None])
            }
            _ => return,
        };
        let kinds = operands.map(|operand| match operand {
            Some(operand) => super::kinds::operand(&self.context(), state, operand).ok(),
            None => Some(ops::STEP),
        });
        for (at, operand) in operands.into_iter().enumerate() {
            let Some((Some(OperandKind::Register), Some(register))) =
                operand.map(|operand| (operand.kind(), operand.register_index()))
            else {
                continue;
            };
            self.hold_present(state, operator, (&kinds[at], &kinds[1 - at]), register);
        }
    }

    /// Holds the register `register` of an operand of kind `kind` as the int32 it is where `other` makes the operation
    /// an int32 one (`ops::checked_present`): its hole checked once, the run restarting as the engine's on one.
    fn hold_present(
        &mut self,
        state: &mut [Val],
        operator: u32,
        (kind, other): (&Option<Val>, &Option<Val>),
        register: u16,
    ) {
        let (Some(kind), Some(other)) = (kind, other) else {
            return;
        };
        let Some(present) =
            ops::checked_present(&self.module.analysis.facts.run, operator, kind, other)
        else {
            return;
        };
        let slot = usize::from(register);
        if let Held::Number(word, RANK_OPTIONAL) = self.read(slot, kind) {
            let held = code::optional_present(self.b, word);
            self.restart_unless(|b, on, restart| code::branch(b, held, on, restart));
            let int32 = code::count(self.b, word);
            self.write(slot, &present, Held::Number(int32, RANK_INT32));
            state[slot] = present;
        }
    }

    /// Holds the `Integer` an element store writes into a growing array of held int32s (`Facts::held_elements`) as
    /// that int32 in `state`, checked exact: one past int32 restarts the run as the engine's.
    fn held_element_store(&mut self, state: &mut [Val], instruction: WideInstruction) {
        let facts = &self.module.analysis.facts;
        let site = match state.get(usize::from(instruction.register_b())) {
            Some(Val::Array(function, pc)) => Some((*function, *pc)),
            Some(Val::Arrays(sites)) => super::union::union_site(facts, &sites.get()).ok(),
            _ => None,
        };
        let slot = usize::from(instruction.register_a());
        let (Some(site), Some(kind @ Val::Integer(_))) = (site, state.get(slot).copied()) else {
            return;
        };
        if !facts.held_elements.contains(&site) {
            return;
        }
        if let Held::Number(number, RANK_NUMBER) = self.read(slot, &kind) {
            let int32 = self.int32_or_restart(number);
            let held = Val::Int(quench_runtime::typed_ir::IntRange::FULL);
            self.write(slot, &held, Held::Number(int32, RANK_INT32));
            state[slot] = held;
        }
    }
}
