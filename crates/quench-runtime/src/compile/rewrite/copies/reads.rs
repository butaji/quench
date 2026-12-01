//! The single-register rewrite of a read of a `Move`'s destination, and the instructions that
//! read a window or a register pair, which no single register replaces.
use super::*;
use crate::bytecode::{FieldLayout, ImmediateLayout, InstructionField};

/// `instruction` with its reads of `destination` moved to `source`, when that is one rewrite of
/// single-register fields: `None` for a wide instruction, a window or a register pair, or when
/// the rewritten read and definition masks are not exactly the original ones with that change.
pub(super) fn forward_read(
    instruction: Instr,
    destination: Register,
    source: Register,
    (uses, definitions): Masks<'_>,
) -> Option<Instr> {
    if instruction.is_wide() || reads_window(instruction.op()) {
        return None;
    }
    let rewritten = substitute_register_read(instruction, destination, source)?;
    let (original, changed) = (instruction.as_wide(), rewritten.as_wide());
    let expected = (uses(original) & !register_bit(destination)) | register_bit(source);
    (uses(changed) == expected && definitions(changed) == definitions(original))
        .then_some(rewritten)
}

/// Whether `op` reads a register window or a register pair, which no single register replaces.
/// A `ConstructArguments` field is treated the same way, since it may read a window.
fn reads_window(op: Op) -> bool {
    matches!(
        op.immediate_layout(),
        ImmediateLayout::CallWindow
            | ImmediateLayout::CallWindowWithEvalFlags
            | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
            | ImmediateLayout::RegisterPair
    ) || InstructionField::ALL.iter().any(|&field| {
        matches!(
            op.field_layout(field),
            FieldLayout::RegisterWindowBase | FieldLayout::ConstructArguments
        )
    })
}
