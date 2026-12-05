//! The kept operands of an inlined callee: the operands the lowering reads in place where the general
//! rename does not take them (`lane_kept`).

use super::*;

/// An inlined callee's instruction the lowering runs with its own operands where the general rename does not take them:
/// an exit-only operation (`inlinable`), whose registers rename for the analyses as the lowering leaves at it and
/// recovery runs the callee's own instruction, a construction, and a nested field lookup, whose site keeps its base
/// (`site_field_read`) so only its result renames; none for an instruction that returns its result but such a lookup.
// HAND-WRITTEN [Operation LoadName; lane handler]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn lane_kept(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
) -> Option<WideInstruction> {
    // Any other instruction that returns its result splits as `unfold::into` splits it.
    let returning = super::super::super::osr_loop::inlined_returning(instruction);
    Some(match () {
        _ if returning && !site_field_read(instruction) => return None,
        _ if is_exit_or_unreceivered_load(instruction) => WideInstruction::new(
            instruction.op(),
            register(instruction.a()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        ),
        _ if super::super::super::meaning_compiled::is_construct(instruction) => {
            super::super::super::meaning_compiled::construct_record(
                register(instruction.a()),
                register(instruction.b()),
                register(instruction.c()),
                instruction.imm(),
            )
        }
        _ if site_field_read(instruction) => kept_field_read(instruction, register, returning),
        _ => return None,
    })
}

/// Whether `instruction` is a throw or a `LoadName` without a receiver: an exit-only operation the lowering leaves at.
fn is_exit_or_unreceivered_load(instruction: WideInstruction) -> bool {
    Operation::<u64, ()>::is_throw(instruction)
        || matches!(
            Operation::<u64, ()>::decode_load_name(instruction, ()),
            Some(Operation::LoadName { receiver: None, .. })
        )
}

/// The kept field read of a `site_field_read` instruction: a returning lookup renames only its
/// result, any other keeps the lookup record with its flags.
fn kept_field_read(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    returning: bool,
) -> WideInstruction {
    if returning {
        return WideInstruction::new(
            instruction.op(),
            register(instruction.result_register()),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        );
    }
    let flags = instruction.result_flags();
    super::super::super::meaning_compiled::get_field_record(
        flags | register(instruction.result_register()),
        instruction.b(),
        instruction.c(),
        instruction.imm(),
    )
}
