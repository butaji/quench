//! Read a register in the representation required by a call or return.
use super::Definer;
use quench_layers::engine::closed::{Homes, Rep};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::Operand;

impl Definer<'_, '_, '_> {
    /// `operand`'s word in representation `rep`: an int32 widens to a binary64, a binary64 the facts prove an int32
    /// narrows.
    pub(super) fn operand(
        &mut self,
        operand: Operand,
        rep: Rep,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<ir::Value, String> {
        let (builder, mut homes) = self.registers(before);
        let (value, held) = homes
            .read(builder, operand)
            .ok_or("an operand no word holds")?;
        match (held, rep) {
            (held, rep) if held == rep => Ok(value),
            (Rep::Int32, Rep::Float64) => Ok(code::widen(self.builder, value)),
            // `rep` is the solve's fact of what this operand passes (a return's or a parameter's join covers it):
            // a binary64 home that also holds Numbers elsewhere holds an int32 here.
            (Rep::Float64, Rep::Int32) => Ok(code::narrow(self.builder, value)),
            (held, rep) => Err(format!("a {held:?} passed as a {rep:?}")),
        }
    }
}
