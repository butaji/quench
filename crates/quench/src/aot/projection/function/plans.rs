//! The plans the running instruction's row reads (`ClosedPlans`), planned from the solve's facts at its pc: the host value,
//! the field, element and environment plans, the allocation a literal makes, and the Error record's message (`message`).
use super::super::homes;
use super::super::refusal::Missing;
use super::allocated::Emitted;
use super::{Definer, source_of};
use quench_layers::engine::closed::{CallPlan, ClosedPlans, ClosedProofs, EdgeGuard, Rep};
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
        let static_result = self.static_result(pc, instruction)?;
        let index = self.index;
        let (named, field, store, (element_read, element_store, element_write)) =
            self.module.world.proven(|proofs| match proofs.property_at(index, pc) {
                Some(Property::Field(access)) => {
                    let (field, store) = self.field_plans(pc, static_result, &access, &mut tickets)?;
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
            call_plan: self.call_plan(pc, &target),
            field,
            store,
            element_read,
            element_store,
            element_write,
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            static_result,
            proofs: tickets,
            ..ClosedPlans::default()
        })
    }

    /// Whether the row at `pc` defines a value the build holds whole, `Rep::Static` where the solve proves it: a register
    /// its successors read so, or a binding's stored register, or a slot the function keeps as a plain local. The shared
    /// row takes this as `ClosedPlans::static_result` and defines no word for it. A script call is never Static here,
    /// since its effects run whatever it returns.
    fn static_result(&self, pc: usize, instruction: WideInstruction) -> Result<bool, Missing> {
        use quench_runtime::bytecode::{Decoder, FieldLayout, InstructionField};
        if let Some(slot) = self.proven(|proofs| proofs.open_at(self.index, pc)) {
            let (program, local) = self.module.set.function(source_of(self.module, self.index)?);
            return Ok(program.function(local as usize).plain_local(program, usize::from(slot)));
        }
        if instruction.op().makes_script_call() {
            return Ok(false);
        }
        let family = instruction.op().staged();
        let binding = matches!(family, Some(Decoder::Names | Decoder::Local));
        if !binding && !matches!(family, Some(Decoder::Value | Decoder::Literal | Decoder::Proved | Decoder::Property)) {
            return Ok(false);
        }
        if let Some(register) = instruction.defined_register() {
            let defined = self.proven(|proofs| proofs.rep_normal(self.index, pc, instruction, register));
            return Ok(homes::proven_rep(defined)? == Some(Rep::Static));
        }
        if binding && instruction.op().field_layout(InstructionField::A) == FieldLayout::Register {
            let stored = self.proven(|proofs| proofs.rep_at(self.index, pc, instruction.register_a()));
            return Ok(homes::proven_rep(stored)? == Some(Rep::Static));
        }
        Ok(false)
    }

    /// The plan of the call at `pc` where its target is a direct or super call: the solve's edge test of it, with the
    /// representation each register holds before the call (`EdgeGuard`). The frame emits the test in the row.
    fn call_plan(&self, pc: usize, target: &Target) -> Option<CallPlan> {
        if !matches!(target, Target::Direct(_) | Target::Super(_)) {
            return None;
        }
        let edge = self.proven(|proofs| proofs.edge_check_at(self.index, pc)).map(|check| {
            let registers = self.module.set.record(self.source).registers;
            let reps: Vec<Option<Rep>> = self.proven(|proofs| {
                (0..registers).map(|register| proofs.register_facts(self.index, pc, quench_runtime::bytecode::Register::from_raw(register)).rep().ok().flatten()).collect()
            });
            EdgeGuard { check, reps }
        });
        Some(CallPlan { edge })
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
