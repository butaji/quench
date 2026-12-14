//! Read a register in the representation required by a call or return.
use super::Definer;
use super::super::refusal::Missing;
use quench_layers::engine::closed::{Homes, Rep};
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::Operand;

impl Definer<'_, '_, '_> {
    /// `operand`'s word in representation `rep`: an int32 widens to a binary64, a binary64 the facts prove an int32
    /// narrows.
    pub(super) fn operand(
        &mut self,
        operand: Operand,
        rep: Rep,
        before: &quench_runtime::staged::abstract_frame::Snapshot,
    ) -> Result<ir::Value, Missing> {
        let (builder, mut homes) = self.registers(before);
        let (value, held) = homes
            .read(builder, operand)
            .ok_or(Missing::NoWordOperand)?;
        quench_layers::engine::closed::convert(builder, value, held, rep)
            .map_err(|_| Missing::Conversion { held, rep })
    }
}
