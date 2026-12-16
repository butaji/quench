//! The message of an Error record a construction makes, planned with its row (`ClosedPlans::error_message`). The solve
//! decides where the message comes from (`Proofs::message_at`, the construction rule of `Abstract::error_construction`);
//! the plan names the record's place for it and the proof its word carries; the construction writes it once its record is
//! allocated (`ClosedFrame::write_message`, from `ClosedPlans::message_write`), so the message is one write of the shared
//! closed plan, never a write by hand.
use super::super::module::data_address;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{ClosedProofs, ErrorMessagePlan};
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::Invocation;
use quench_runtime::staged::lifetime::Placed;
use quench_facts::held::{ConstantKind, StoredProof};
use quench_runtime::staged::proofs::{Host, MessageSource, Raised, Site, Target};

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
        let source = self.error_message_source(pc, instruction)?;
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
        let empty = match source {
            MessageSource::Empty => Some(self.empty_word()?),
            MessageSource::Register(_) => None,
        };
        Ok(Some(ErrorMessagePlan { place, source, store: tickets.push(store), empty }))
    }

    /// Where the message of the Error record that the call at `pc` builds comes from. A message held
    /// in a register must outlive the activation the record is built in.
    fn error_message_source(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Result<MessageSource, Missing> {
        let first = self.first_argument(instruction)?;
        let source = self
            .proven(|proofs| proofs.message_at(self.index, pc, first))
            .ok_or_else(|| {
                Missing::Storage("an Error record whose message the solve does not decide".into())
            })?;
        if let MessageSource::Register(register) = source {
            self.returnable_at(register)?.spend();
        }
        Ok(source)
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

    /// The word of the assertion text, where the row is an undecided `assert` with no message (`Host::Assert`), or raises
    /// the assertion text (`Host::Raise` of `Raised::Text`): the static
    /// data the closed program declares once, as the empty string's is. `None` where the row is no such assert.
    pub(super) fn assertion_word(&mut self, pc: usize) -> Result<Option<ir::Value>, Missing> {
        let host = self.proven(|proofs| proofs.host_at(self.index, pc));
        if !matches!(host, Host::Assert { message: None, .. } | Host::Raise { raised: Raised::Text, .. }) {
            return Ok(None);
        }
        let text = self
            .module
            .set
            .find_text("assertion failed!")
            .ok_or_else(|| Missing::Storage("the assertion text is not in the program".into()))?;
        let data = self
            .module
            .string_data(text)
            .ok_or_else(|| Missing::Storage("the assertion text has no data".into()))?;
        Ok(Some(data_address(self.builder, data)))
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
