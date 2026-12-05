//! The frame slots that hold a value's home: a loaded local, a capture, or a field of `this`.
use super::*;

/// The frame slot that holds the value `register` holds at `pc`: the home it was loaded from (`loaded_local`: a
/// local, a capture's, a field of `this`), else the register of the first read of its access path in its run
/// (`paths::first_read`), else the register itself. Every write of a slot ends its bounds (`kinds::unbind`).
pub(crate) fn holder(cx: &Context<'_>, pc: usize, register: u16) -> u16 {
    let slot = loaded_local(cx, pc, register)
        .or_else(|| paths::first_read(cx, pc, register).map(usize::from))
        .unwrap_or(usize::from(register));
    u16::try_from(slot)
        .ok()
        .filter(|slot| *slot != kinds::UNHELD)
        .unwrap_or(kinds::UNHELD)
}

/// The home past the registers of the local that the instruction before `pc` in its block loaded into `register`,
/// where nothing between rewrote the register or the local and no jump lands between: the comparison at `pc` reads
/// the local's value, so what it proves of the register it proves of the local.
pub(crate) fn loaded_local(cx: &Context<'_>, pc: usize, register: u16) -> Option<usize> {
    let code = cx.bodies.code(cx.function);
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut at = pc;
    while at > 0 {
        if lands(at) {
            return None;
        }
        at -= 1;
        let instruction = code[at];
        if let Some(home) = load_home(cx, instruction, register, &code[at + 1..pc]) {
            return home;
        }
        if instruction
            .written_registers()
            .any(|written| written == register)
            || instruction.op().control_flow_layout()
                != quench_runtime::bytecode::ControlFlowLayout::Fallthrough
        {
            return None;
        }
    }
    None
}

/// The home a load of `register` by `instruction` keeps, judged against the instructions `later` that follow it before the
/// comparison. `Some` where `instruction` loads the register (the inner `None` where that load keeps no home); `None`
/// where it does not.
fn load_home(
    cx: &Context<'_>,
    instruction: WideInstruction,
    register: u16,
    later: &[WideInstruction],
) -> Option<Option<usize>> {
    let traits = instruction.op().traits();
    // A capture read is forwarded to its next read (`heap::capture_home`), so the bound holds there too.
    if traits.has(Traits::CAPTURE_LOAD) && instruction.result_register() == register {
        return Some(capture_home_at(cx, instruction, later));
    }
    // A read of `this`'s field is kept in its home (`heap::this_home`) until a store of the field or a call.
    if instruction.defined_register() == Some(register) && !traits.has(Traits::OWN_FIELD_WRITE) {
        if let Some(atom) = heap::this_atom(instruction) {
            return Some(this_field_home(cx, atom, later));
        }
    }
    if traits.has(Traits::FRAME_LOCAL_LOAD) && instruction.result_register() == register {
        return Some(frame_local_home(cx, instruction, later));
    }
    None
}

/// The home of a capture read `instruction` loaded, where no store to the same capture lies before the comparison.
fn capture_home_at(
    cx: &Context<'_>,
    instruction: WideInstruction,
    later: &[WideInstruction],
) -> Option<usize> {
    let home = heap::capture_home(cx, instruction)?;
    let rewritten = later.iter().any(|next| {
        next.op().traits().has(Traits::CAPTURE_STORE)
            && (next.capture_depth(), next.capture_slot())
                == (instruction.capture_depth(), instruction.capture_slot())
    });
    (!rewritten).then_some(home)
}

/// The home of a read of `this`'s field `atom`, unless a store of the field or a script call lies before the comparison.
fn this_field_home(cx: &Context<'_>, atom: u32, later: &[WideInstruction]) -> Option<usize> {
    let home = heap::this_home(cx, atom)?;
    let rewritten = later
        .iter()
        .any(|next| heap::this_atom(*next) == Some(atom) || next.op().makes_script_call());
    (!rewritten).then_some(home)
}

/// The home past the registers of the frame local a load `instruction` reads, unless a store to that slot lies before the
/// comparison.
fn frame_local_home(
    cx: &Context<'_>,
    instruction: WideInstruction,
    later: &[WideInstruction],
) -> Option<usize> {
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    let rewritten = later.iter().any(|next| {
        next.op().traits().has(Traits::STORES_LOCAL_SLOT)
            && usize::from(quench_runtime::staged::window_slot(next.imm())) == slot
    });
    (!rewritten).then_some(cx.registers + slot)
}

/// The registers that hold `register`'s value at the comparison at `pc`: each a register copy (the catalog's
/// register-copy column) of it, or that it copies, in the block before `pc` (no jump lands between), with
/// neither register written again before the comparison.
pub(super) fn register_copies(cx: &Context<'_>, pc: usize, register: u16) -> Vec<u16> {
    let code = cx.bodies.code(cx.function);
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut copies = Vec::new();
    let mut at = pc;
    while at > 0 && !lands(at) {
        at -= 1;
        let instruction = code[at];
        let copy = instruction.op().copies_register();
        let later = &code[at + 1..pc];
        if instruction.written_registers().any(|w| w == register) {
            // A copy into the register: its source holds the value too, where neither is written since.
            if let Some(from) = copy
                .then(|| instruction.register_b())
                .filter(|&from| from != register && unchanged_between(later, from, register))
            {
                copies.push(from);
            }
            break;
        }
        // A copy of the register into another: that one holds the value, where it is not written since.
        if copy
            && instruction.register_b() == register
            && unchanged_between(later, instruction.result_register(), register)
        {
            copies.push(instruction.result_register());
        }
    }
    copies
}

fn unchanged_between(range: &[WideInstruction], a: u16, b: u16) -> bool {
    !range
        .iter()
        .any(|i| i.written_registers().any(|w| w == a || w == b))
}
