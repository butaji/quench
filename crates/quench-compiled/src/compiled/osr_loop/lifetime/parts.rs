use super::*;

/// Pins the registers a field operand of `instruction` names: a write, read-write or optional register, or
/// the registers of a register window.
pub(super) fn pin_field_registers(instruction: WideInstruction, pinned: &mut BTreeSet<Register>) {
    for (field, raw) in [
        (InstructionField::A, instruction.a()),
        (InstructionField::B, instruction.b()),
        (InstructionField::C, instruction.c()),
    ] {
        match instruction.op().field_layout(field) {
            FieldLayout::WriteRegister
            | FieldLayout::ReadWriteRegister
            | FieldLayout::OptionalRegister
            | FieldLayout::OptionalReadRegister => {
                pinned.insert(Register::from_raw(raw));
            }
            FieldLayout::RegisterWindowBase => {
                let registers = instruction.register_window();
                pinned.extend((0..registers.count).map(|index| registers.base.offset(index)));
            }
            FieldLayout::LoopWindowBase => {
                pinned.extend(
                    (0..quench_runtime::bytecode::LOOP_WINDOW_LEN)
                        .map(|index| Register::from_raw(raw.saturating_add(index))),
                );
            }
            _ => {}
        }
    }
}

/// Renames the receivers of `region`'s fields and field stores from their analysis registers to the VM's
/// (`original`).
pub(super) fn restore_receivers(region: &mut LoopRegion, original: &[Register]) {
    let vm = |register: Register| original[register.index()];
    let receivers = region
        .fields
        .iter_mut()
        .map(|field| &mut field.receiver)
        .chain(
            region
                .field_store_sites
                .iter_mut()
                .map(|store| &mut store.receiver),
        );
    for receiver in receivers {
        if let FieldReceiver::Register(register) = receiver {
            *register = vm(*register);
        }
    }
}
