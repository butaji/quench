//! How a promoted frame rewrites each of its instructions: a promoted access becomes a register
//! move or operand, a dead-zone opening disappears (`rewrite_promoted`).
use super::*;

/// What a promoted frame does with one of its instructions.
pub(super) enum Rewritten {
    /// The instruction is gone: a dead-zone opening of a register.
    Dropped,
    /// The instruction stays as it was.
    Kept,
    /// The instruction becomes this one.
    Changed(WideInstruction),
}

/// `instruction`, whose frame slots are promoted per `register`, as the code it becomes. A store
/// that also keeps its value in a register is emitted as a move into `code` before it.
pub(super) fn rewrite_promoted(
    instruction: WideInstruction,
    register: &impl Fn(usize) -> Option<Register>,
    code: &mut Vec<Instr>,
    wide: &mut Vec<WideInstruction>,
) -> Rewritten {
    let op = instruction.op();
    let promoted = instruction
        .immediate_as(ImmediateRole::LocalSlot)
        .and_then(|slot| register(slot as usize));
    match promoted {
        Some(_) if op.traits().has(Traits::TDZ_INITIALIZE) => Rewritten::Dropped,
        Some(source) if op.traits().has(Traits::PLAIN_LOCAL_LOAD) => {
            Rewritten::Changed(WideInstruction::new(
                REGISTER_MOVE,
                Register::from_raw(instruction.a()),
                source,
                Register::from_raw(0),
                0,
            ))
        }
        Some(target) if op.traits().has(Traits::PLAIN_LOCAL_STORE) => {
            Rewritten::Changed(promoted_store(instruction, target, code, wide))
        }
        _ => rewrite_operands(instruction, register),
    }
}

/// The move a promoted store becomes. A store that also keeps its value in a register becomes two
/// moves: the store itself goes into `code`, and the copy is returned. The copy reads the local,
/// not the stored value, so the value's register is dead after the store and its producer can
/// compute straight into the local (`coalesce_distant_producer_moves`); copy propagation then lets
/// the copy's reader read the local (`forward_move_sources`). A copy into the stored value's own
/// register already holds the value and needs no move.
fn promoted_store(
    instruction: WideInstruction,
    target: Register,
    code: &mut Vec<Instr>,
    wide: &mut Vec<WideInstruction>,
) -> WideInstruction {
    let source = instruction.register_a();
    match instruction
        .optional_register_b()
        .filter(|&copy| copy != source)
    {
        Some(copy) => {
            let store =
                WideInstruction::new(REGISTER_MOVE, target, source, Register::from_raw(0), 0);
            code.push(encode(
                store,
                Instr::new(
                    NOP,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    0,
                ),
                wide,
            ));
            WideInstruction::new(REGISTER_MOVE, copy, target, Register::from_raw(0), 0)
        }
        None => WideInstruction::new(REGISTER_MOVE, target, source, Register::from_raw(0), 0),
    }
}

/// `instruction` with its operands that name promoted slots moved to their registers. A field read
/// fused onto a local (`rewrite::LocalField`) reads the register the local now lives in, as the
/// load it absorbed would have.
fn rewrite_operands(
    mut instruction: WideInstruction,
    register: &impl Fn(usize) -> Option<Register>,
) -> Rewritten {
    let mut changed = false;
    if let Some(target) = instruction
        .local_field_base()
        .and_then(|local| register(usize::from(local)))
    {
        instruction.set_b(crate::bytecode::FieldBase::register(target).0);
        changed = true;
    }
    for field in [InstructionField::B, InstructionField::C] {
        if !instruction.op().field_layout(field).holds_operand() {
            continue;
        }
        let operand = Operand(instruction.field_value(field));
        if let Some(slot) = operand.local_index()
            && let Some(target) = register(usize::from(slot))
        {
            let operand = Operand::register(target);
            if field == InstructionField::B {
                instruction.set_operand_b(operand);
            } else {
                instruction.set_operand_c(operand);
            }
            changed = true;
        }
    }
    if changed {
        Rewritten::Changed(instruction)
    } else {
        Rewritten::Kept
    }
}
