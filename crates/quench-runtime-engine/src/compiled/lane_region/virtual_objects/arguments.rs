//! The argument words of a kept construction, stored in a stack slot for its allocation.

use super::*;

impl Lowering<'_, '_> {
    /// Stores the values of a construction's `arguments` in a stack slot, and returns the slot's address.
    pub(super) fn argument_words(&mut self, arguments: &[Variable]) -> ir::Value {
        let count = arguments.len();
        let slot = self.builder.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            (count.max(1) * size_of::<Value>()) as u32,
            align_of::<Value>().trailing_zeros() as u8,
        ));
        for (index, variable) in arguments.iter().enumerate() {
            let bits = self.builder.use_var(*variable);
            self.slot_store(slot, Lane::I64, bits, (index * size_of::<Value>()) as i32);
        }
        self.slot_address(slot, 0)
    }
}
