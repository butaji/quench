//! The control a function's rows end in, realized as returns and refusals; jumps and branches are realized by the
//! rows themselves (`closed::step` on `ClosedPlans::successors`).
use super::super::homes;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::Flow;
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::ir::types;
use quench_runtime::bytecode::{Operand, Register};

impl Definer<'_, '_, '_> {
    /// The control a row ends in that the driver realizes: a return, or a refusal for a raise or branch table.
    pub(super) fn flow(
        &mut self,
        flow: Flow,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<bool, Missing> {
        match flow {
            Flow::Return(register) => self.ret(register, before)?,
            Flow::Raise(_) => return Err(Missing::Throw),
            Flow::Table(..) => return Err(Missing::BranchTable),
            Flow::Jump | Flow::Branch(_) => unreachable!("a row realizes its jumps and branches"),
        }
        Ok(false)
    }

    /// Returns `register` as the signature returns it; the entry returns status 0.
    pub(super) fn ret(
        &mut self,
        register: Register,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<(), Missing> {
        if self.module.is_root(self.index) {
            let status = code::constant(self.builder, types::I32, 0);
            code::ret(self.builder, &[status]);
            return Ok(());
        }
        let Some(rep) = self
            .signature
            .returned
            .filter(|rep| homes::machine(*rep).is_some())
        else {
            code::ret(self.builder, &[]);
            return Ok(());
        };
        let value = self.operand(Operand::register(register), rep, before)?;
        code::ret(self.builder, &[value]);
        Ok(())
    }
}
