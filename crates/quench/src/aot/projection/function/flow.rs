//! The control a function's rows end in, realized as returns and refusals; jumps and branches are realized by the
//! rows themselves (`closed::step` on `ClosedPlans::successors`). A return leaves the activation with its value, so it
//! takes a `Returnable`: the solve's proof that the value's record outlives the activation (`HeldLifetime::returnable`).
use super::super::homes;
use super::super::module::Edge;
use super::super::refusal::Missing;
use super::Definer;
use quench_layers::engine::closed::{Flow, Rep};
use quench_layers::engine::closed_code as code;
use quench_layers::engine::closed_code::ir;
use quench_layers::engine::closed_code::ir::types;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::lifetime::Returnable;
use quench_runtime::staged::proofs::RowFacts;
use quench_runtime::staged::thrown::Thrown;

impl Definer<'_, '_, '_> {
    /// The control a row ends in that the driver realizes: a return, or a refusal for a raise or branch table.
    pub(super) fn flow(&mut self, flow: Flow, before: &RowFacts) -> Result<bool, Missing> {
        match flow {
            Flow::Return(register) => {
                let returnable = self.returnable_at(register)?;
                self.ret(register, returnable, before)?;
            }
            Flow::Raise(register) => {
                self.raise(register, before)?;
            }
            Flow::Table(..) => return Err(Missing::BranchTable),
            Flow::Jump | Flow::Branch(_) => unreachable!("a row realizes its jumps and branches"),
        }
        Ok(false)
    }

    /// Whether row `pc` lies in a try: a throw or a throwing call there resumes at the row's catch block (`catch_at`).
    pub(super) fn in_try(&self, pc: usize) -> bool {
        self.module.set.record(self.source).handler_at(pc as u32).is_some()
    }

    /// Raises `register`'s value through the throw edge, which resumes at the handler the caller frames name, or ends
    /// the run uncaught. The value's word is its representation's (a Number passes its bits); a value no kind names is
    /// refused.
    fn raise(&mut self, register: Register, before: &RowFacts) -> Result<(), Missing> {
        let thrown = self.proven(|proofs| proofs.thrown_at(self.index, self.row, register));
        let kind = thrown.kind().ok_or(Missing::ThrowOf(thrown))?;
        if thrown == Thrown::Number && self.in_try(self.row) {
            return Err(Missing::NumberInTry);
        }
        let word = match thrown {
            Thrown::Number => {
                let number = self.operand(Operand::register(register), Rep::Float64, before)?;
                code::number_bits(self.builder, number)
            }
            Thrown::Text | Thrown::Other => self.operand(Operand::register(register), Rep::Word, before)?,
            // An Error record leaves the activation with the throw, so its lifetime must allow it, as a return's does.
            Thrown::ErrorRecord => {
                self.returnable_at(register)?;
                self.operand(Operand::register(register), Rep::Word, before)?
            }
        };
        let kind = code::constant(self.builder, types::I32, i64::from(kind));
        self.edge(Edge::Throw, &[word, kind]);
        code::unreachable(self.builder);
        Ok(())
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
