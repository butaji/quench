//! The kept operands of an inlined callee: the operands the lowering reads in place where the general
//! rename does not take them (`kept_in_lane`).

use super::*;
use quench_runtime::staged::row_facts::RowFacts;

/// An inlined callee's instruction the lowering runs with its own operands where the general rename does not take them:
/// an exit-only operation (`inlinable`), whose registers rename for the analyses as the lowering leaves at it and
/// recovery runs the callee's own instruction, a construction, and a nested field lookup, whose site keeps its base
/// (`site_field_read`) so only its result renames; none for an instruction that returns its result but such a lookup.
pub(super) fn kept_in_lane(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
) -> Option<WideInstruction> {
    // Any other instruction that returns its result splits as `unfold::into` splits it.
    let returning = super::super::super::osr_loop::inlined_returning(instruction);
    Some(match () {
        _ if returning && !site_field_read(instruction) => return None,
        _ if is_exit_or_unreceivered_load(instruction) => WideInstruction::new(
            instruction.op(),
            register(Register::from_raw(instruction.a())),
            Register::from_raw(instruction.b()),
            Register::from_raw(instruction.c()),
            instruction.imm(),
        ),
        _ if RowFacts::of(instruction).construct => {
            super::super::super::meaning_compiled::construct_record(
                register(Register::from_raw(instruction.a())),
                register(Register::from_raw(instruction.b())).raw(),
                register(Register::from_raw(instruction.c())).raw(),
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
        || RowFacts::of(instruction).receiverless_load_name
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
            Register::from_raw(instruction.b()),
            Register::from_raw(instruction.c()),
            instruction.imm(),
        );
    }
    let flags = instruction.result_flags();
    super::super::super::meaning_compiled::field_read_record(
        Register::from_raw(flags | register(instruction.result_register()).raw()),
        instruction.b(),
        instruction.c(),
        instruction.imm(),
    )
}
