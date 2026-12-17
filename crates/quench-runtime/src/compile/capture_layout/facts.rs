use super::*;

/// The captures a function's instructions address, as (depth, slot) with the depth counted from
/// the function itself, each once and in order.
pub(super) fn captured_addresses(function: &Function) -> Vec<(u32, u16)> {
    let mut captures: Vec<(u32, u16)> = function
        .stored_instructions_of(Op::addresses_capture)
        .map(|instruction| (u32::from(instruction.capture_depth()) + 1, instruction.capture_slot()))
        .collect();
    captures.sort_unstable();
    captures.dedup();
    captures
}

/// The stores of a function's code to a local slot (depth 0) or a capture, as (depth, slot).
pub(super) fn local_and_capture_stores(function: &Function) -> Vec<(u32, u16)> {
    function
        .instructions_of(|op| writes_local(op) || op == Op::StoreCapture)
        .filter_map(|instruction| {
            if instruction.op() == Op::StoreCapture {
                Some((u32::from(instruction.capture_depth()) + 1, instruction.capture_slot()))
            } else {
                Some((0, u16::try_from(instruction.local_slot()).ok()?))
            }
        })
        .collect()
}

/// Whether `op` stores to a local slot: an op whose immediate names one and that does not load it.
pub(super) fn writes_local(op: Op) -> bool {
    op.immediate_role() == crate::bytecode::ImmediateRole::LocalSlot
        && !matches!(op, Op::LoadLocal | Op::LoadLocalPlain | Op::LoadEnvLocal)
}

/// The slots of `function`'s compiler bindings, which the runtime finds by name in its
/// environment, so they live there whether or not a closure captures them.
pub(super) fn named_environment_slots<'f>(
    function: &'f Function,
    atoms: &'f CompilerAtoms<'_>,
) -> impl Iterator<Item = u16> + 'f {
    function
        .local_atoms
        .iter()
        .enumerate()
        .filter(|(_, atom)| {
            atoms
                .get(atom.index())
                .is_some_and(crate::bytecode::local_name_requires_environment)
        })
        .filter_map(|(slot, _)| u16::try_from(slot).ok())
}

/// The slots of `function`'s bindings that the runtime finds by name from outside its
/// activation (`local_name_read_by_name`).
pub(super) fn slots_read_by_name<'f>(
    function: &'f Function,
    atoms: &'f CompilerAtoms<'_>,
) -> impl Iterator<Item = u16> + 'f {
    function
        .local_atoms
        .iter()
        .enumerate()
        .filter(|(_, atom)| {
            atoms.get(atom.index()).is_some_and(|name| {
                crate::bytecode::local_name_read_by_name(name, || {
                    function.environment_atoms.contains(*atom)
                })
            })
        })
        .filter_map(|(slot, _)| u16::try_from(slot).ok())
}

#[cfg(test)]
#[test]
fn wide_capture_facts_preserve_store_occurrences_and_storage_coverage() {
    use crate::bytecode::{FunctionDraft, ImmediateLayout, Instr, KeyRule, ProgramBuilder, WideInstruction};

    let mut builder = ProgramBuilder::new(KeyRule::CoerceToString, "");
    let store = |slot| {
        WideInstruction::new(Op::StoreCapture, 0, 0, 0, ImmediateLayout::capture_immediate(2, slot))
    };
    let reference = Instr::wide(1).unwrap();
    builder.add_function(FunctionDraft {
        code: vec![
            reference,
            Instr::new(Op::Nop, 0, 0, 0, 0),
            Instr::wide(2).unwrap(),
            reference,
        ],
        wide: vec![store(7), store(8), WideInstruction::new(Op::StoreLocal, 0, 0, 0, 9)],
        ..Default::default()
    });
    let program = builder.build();
    let f = &program.functions[0];
    assert_eq!(captured_addresses(f), [(3, 7), (3, 8)]);
    assert_eq!(local_and_capture_stores(f), [(3, 8), (0, 9), (3, 8)]);
    assert_eq!(f.stored_instructions_of(Op::addresses_capture).count(), 2);
}

#[cfg(test)]
#[test]
fn projections_agree_with_decoding_then_filtering() {
    use crate::bytecode::{FunctionDraft, Instr, KeyRule, ProgramBuilder, WideInstruction};

    let mut draft = FunctionDraft::default();
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        if op.is_wide_marker() {
            continue;
        }
        if let Some(packed) = Instr::try_new(op, 0, 0, 0, 0) {
            draft.code.push(packed);
        }
        draft.code.push(Instr::wide(draft.wide.len()).unwrap());
        draft.wide.push(WideInstruction::new(op, 0, 0, 0, 0));
    }
    let mut builder = ProgramBuilder::new(KeyRule::CoerceToString, "");
    builder.add_function(draft);
    let program = builder.build();
    let f = &program.functions[0];
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        let wanted = |candidate| candidate == op;
        let expected = f.code.iter().map(|&p| f.widened(p)).filter(|i| wanted(i.op()));
        assert!(f.instructions_of(wanted).eq(expected));
        let narrow = f.code.iter().filter(|p| !p.is_wide() && wanted(p.op()));
        let wide = f.wide.iter().filter(|i| wanted(i.op()));
        assert_eq!(f.stored_instructions_of(wanted).count(), narrow.count() + wide.count());
    }
}
