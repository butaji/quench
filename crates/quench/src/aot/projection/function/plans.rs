//! The plans the running instruction's row reads (`ClosedPlans`), planned from the solve's facts at its pc: the host value,
//! the field, element and environment plans, the allocation a literal makes, and the Error record's message (`message`).
use super::super::refusal::Missing;
use super::Definer;
use super::allocated::Emitted;
use quench_layers::engine::closed::{ClosedPlans, ClosedProofs};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::proofs::{Making, Property, RowFacts, Target};

impl Definer<'_, '_, '_> {
    pub(super) fn plans(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<ClosedPlans, Missing> {
        let host = self.host_value(pc, before)?;
        let mut tickets = ClosedProofs::default();
        let target = self.proven(|proofs| proofs.target_at(self.index, pc));
        let index = self.index;
        let (named, field, store, (element_read, element_store, element_write)) =
            self.module.world.proven(|proofs| match proofs.property_at(index, pc) {
                Some(Property::Field(access)) => {
                    let (field, store) = self.field_plans(pc, instruction, &access, &mut tickets)?;
                    Ok((Some(access.atom()), field, store, (None, None, None)))
                }
                Some(Property::Element(access)) => {
                    let plans = self.element_plans(pc, &access, &mut tickets).map_err(Missing::Storage)?;
                    Ok((None, None, None, plans))
                }
                None => Ok::<_, Missing>((None, None, None, (None, None, None))),
            })?;
        let made = self.making(pc)?;
        let environment = self.environment_plan(self.proven(|proofs| proofs.environment_at(self.index, pc)), &mut tickets)?;
        let truncated_sum = self.signature.wraps.proof_at(pc);
        let error_message = self.error_message_plan(pc, instruction, &target, &mut tickets)?;
        Ok(ClosedPlans {
            allocated: made.as_ref().map(Emitted::record),
            text: self.text_host(pc),
            named,
            clock: matches!(target, Target::Clock),
            line: matches!(target, Target::Line),
            slot: environment,
            environment: true,
            generic: true,
            call: true,
            unobserved_return_count: self.proven(|proofs| proofs.unobserved_return_count(self.source)),
            truncated_sum,
            host,
            error_message,
            field,
            store,
            element_read,
            element_store,
            element_write,
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            proofs: tickets,
            ..ClosedPlans::default()
        })
    }

    /// The record the row at `pc` makes, where the solve proves one: an empty record's or an array's (`Making`).
    fn making(&mut self, pc: usize) -> Result<Option<Emitted>, Missing> {
        Ok(match self.proven(|proofs| proofs.making_at(self.index, pc)) {
            Some(Making::Record(site)) => Some(self.record(self.proof_of(site))),
            Some(Making::Array(site)) => Some(self.allocate_array(site).map_err(Missing::Storage)?),
            None => None,
        })
    }
}
