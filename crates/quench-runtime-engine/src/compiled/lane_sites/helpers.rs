use super::*;

/// Whether the instruction stores a global name (`true`) or reads one for `typeof` (`false`); `None` for others.
pub(super) fn global_store_flag(instruction: WideInstruction) -> Option<bool> {
    // A strict code's reference (`strict_reference_step`): its store (no register defined) holds the slot as a
    // `StoreName` does, its resolution reads it.
    Some(
        if quench_runtime::staged::strict_reference_step(instruction) {
            instruction.written_registers().next().is_none()
        } else {
            match quench_runtime::staged::Operation::<(), ()>::decode(
                instruction,
                quench_runtime::staged::DecodeContext::EMPTY,
            )? {
                quench_runtime::staged::Operation::GlobalWrite {
                    initialize: false, ..
                } => true,
                quench_runtime::staged::Operation::GlobalTypeof { .. } => false,
                _ => return None,
            }
        },
    )
}
