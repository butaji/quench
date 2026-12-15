//! The control a function's rows end in, realized as returns and refusals; jumps and branches are realized by the
//! rows themselves (`closed::step` on `ClosedPlans::successors`). A return leaves the activation with its value, so it
//! takes a `Returnable`: the solve's proof that the value's record outlives the activation (`HeldLifetime::returnable`).
use super::super::homes;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::Flow;
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::ir;
use quench_layers::engine::closed_code::ir::types;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::proofs::RowFacts;
use quench_runtime::staged::lifetime::Returnable;

impl Definer<'_, '_, '_> {
    /// The control a row ends in that the driver realizes: a return, or a refusal for a raise or branch table.
    pub(super) fn flow(&mut self, flow: Flow, before: &RowFacts) -> Result<bool, Missing> {
        match flow {
            Flow::Return(register) => {
                let returnable = self.returnable_at(register)?;
                self.ret(register, returnable, before)?;
            }
            Flow::Raise(_) => return Err(Missing::Throw),
            Flow::Table(..) => return Err(Missing::BranchTable),
            Flow::Jump | Flow::Branch(_) => unreachable!("a row realizes its jumps and branches"),
        }
        Ok(false)
    }

    /// The return proof of `register` before the row being defined: its value may leave the activation.
    pub(super) fn returnable_at(&self, register: Register) -> Result<Returnable, Missing> {
        let held = self.proven(|proofs| proofs.lifetime_at(self.index, self.row, register));
        held.returnable().ok_or(Missing::Escapes { via: "a return", held })
    }

    /// The return proof of the function's result over all its returns (`Proofs::lifetime_returned`), for a row that returns
    /// the value it defines.
    pub(super) fn returned_value(&self) -> Result<Returnable, Missing> {
        let held = self.proven(|proofs| proofs.lifetime_returned(self.index));
        held.returnable().ok_or(Missing::Escapes { via: "a return", held })
    }

    /// Returns `register` as the signature returns it; the entry returns status 0.
    pub(super) fn ret(&mut self, register: Register, returnable: Returnable, before: &RowFacts) -> Result<(), Missing> {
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
        let word = self.operand(Operand::register(register), rep, before)?;
        code::ret(self.builder, &[returning(returnable, word)]);
        Ok(())
    }
}

/// The word a return leaves the activation with, under the proof that its record may leave it.
fn returning(_returnable: Returnable, word: ir::Value) -> ir::Value {
    word
}
