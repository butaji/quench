//! The message of an Error record a construction makes, planned with its row (`ClosedPlans::error_message`). The solve
//! decides where the message comes from (`Proofs::message_at`, the construction rule of `Abstract::error_construction`);
//! the plan names the record's place for it and the proof its word carries; the construction writes it once its record is
//! allocated (`write_message`), so the message is one write of the shared closed plan, never a write by hand.
use super::super::module::data_address;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{ClosedProofs, ErrorMessagePlan, MessageWrite, Rep};
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{Operand, Register, WideInstruction};
use quench_runtime::staged::Invocation;
use quench_runtime::staged::lifetime::Placed;
use quench_facts::held::{ConstantKind, StoredProof};
use quench_runtime::staged::proofs::{MessageSource, RowFacts, Site, Target};

impl Definer<'_, '_, '_> {
    /// The message plan of the row at `pc`: for an Error record its construction makes (`Target::Allocated`) or tags
    /// (`Target::SuperError`), the place its message is held at, where the message comes from, and the proof its word
    /// carries. `None` where the row makes no Error record (an array, or any other call).
    pub(super) fn error_message_plan(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        target: &Target,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<ErrorMessagePlan>, Missing> {
        let site = match target {
            Target::Allocated(site) | Target::SuperError(site) => *site,
            _ => return Ok(None),
        };
        if self.module.storage.error_class(site).is_none() {
            return Ok(None);
        }
        let first = self.first_argument(instruction)?;
        let source = self
            .proven(|proofs| proofs.message_at(self.index, pc, first))
            .ok_or_else(|| Missing::Storage("an Error record whose message the solve does not decide".into()))?;
        // The message is held by the record, so it must outlive the activation the record is built in.
        if let MessageSource::Register(register) = source {
            self.returnable_at(register)?.spend();
        }
        // A record kept in registers has no memory for its message word.
        if matches!(self.proof_of(site), Placed::Register(_)) {
            return Err(Missing::Storage("an Error record kept in registers".into()));
        }
        let place = self
            .module
            .storage
            .error_message(site)
            .ok_or_else(|| Missing::Storage("an Error record with no message place".into()))?;
        let store = self.message_proof(source, pc, site)?;
        Ok(Some(ErrorMessagePlan { place, source, store: tickets.stored.push(store) }))
    }

    /// The first argument register of the call `instruction` decodes, where it passes one.
    fn first_argument(&self, instruction: WideInstruction) -> Result<Option<Register>, Missing> {
        let context = self.module.set.context(self.source);
        let call = Invocation::of(instruction, context)
            .ok_or_else(|| Missing::Storage("an Error record's construction the row does not decode".into()))?;
        let (program, _) = self.module.set.function(self.source);
        Ok(call.arguments.registers(&program.method_arguments).next())
    }

    /// The proof that the message `source` gives may be stored in the Error record `site` (`Proofs::store_into`): the
    /// empty string is a static word no allocation backs.
    fn message_proof(&self, source: MessageSource, pc: usize, site: Site) -> Result<StoredProof, Missing> {
        match source {
            MessageSource::Empty => Ok(StoredProof::of_constant(ConstantKind::Text)),
            MessageSource::Register(register) => self
                .proven(|proofs| proofs.store_into(self.index, pc, register, &[site]))
                .ok_or_else(|| Missing::StoreHome { name: "message".to_owned() }),
        }
    }

    /// Writes the message of the Error record `record` a construction made, by its row's write (`plan`, from
    /// `ClosedPlans::message_write`): the message's word, read at `before`, goes to the plan's place. `None` writes nothing.
    pub(super) fn write_message(
        &mut self,
        plan: Option<MessageWrite>,
        record: ir::Value,
        before: &RowFacts,
    ) -> Result<(), Missing> {
        let Some(plan) = plan else {
            return Ok(());
        };
        let word = self.message_word(plan.source, before)?;
        plan.write(self.builder, record, word);
        Ok(())
    }

    /// The word of an Error record's message: the register's value, or the empty string's word.
    fn message_word(&mut self, source: MessageSource, before: &RowFacts) -> Result<ir::Value, Missing> {
        match source {
            MessageSource::Register(register) => self.operand(Operand::register(register), Rep::Word, before),
            MessageSource::Empty => self.empty_word(),
        }
    }

    /// The word of the empty string: the address of its static data, which the closed program declares once.
    fn empty_word(&mut self) -> Result<ir::Value, Missing> {
        let text = self.module.set.empty_text();
        let data = self
            .module
            .string_data(text)
            .ok_or_else(|| Missing::Storage("the empty string has no data".into()))?;
        Ok(data_address(self.builder, data))
    }
}
