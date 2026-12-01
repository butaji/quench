//! The values an element read makes: a string's unit or the row its array takes.

use super::*;

impl Lowering<'_, '_> {
    /// The value an element read of `key` from `base` makes: a string's unit where no loop array holds
    /// the base, else the row the read's array takes.
    pub(super) fn element_value(
        &mut self,
        state: &mut State,
        pc: usize,
        (destination, base, key): (Register, Register, quench_runtime::bytecode::Operand),
        array: Option<LoopArray>,
        exit: ir::Block,
    ) -> ir::Value {
        match (array, key.register_index()) {
            // A base no loop array holds, read by a register key: a string's unit (`string_or_row`).
            (None, Some(index)) => {
                let string_within = self.analysis.ranges.string_in_bounds(pc);
                self.string_or_row(
                    state,
                    pc,
                    (destination, base, index, key),
                    string_within,
                    exit,
                )
            }
            _ => self.element_read_row(
                state,
                pc,
                array.is_some(),
                exit,
                Operation::ElementRead {
                    base,
                    key,
                    destination,
                },
            ),
        }
    }
}
