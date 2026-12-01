use super::*;

/// The captures a function's instructions address, as (depth, slot) with the depth counted from
/// the function itself, each once and in order.
pub(super) fn captured_addresses(function: &Function) -> Vec<(u32, u16)> {
    let mut captures: Vec<(u32, u16)> = function
        .code
        .iter()
        .filter(|instruction| instruction.op().addresses_capture())
        .map(|instruction| (instruction.capture_depth(), instruction.capture_slot()))
        .chain(
            function
                .wide
                .iter()
                .filter(|instruction| instruction.op().addresses_capture())
                .map(|instruction| (instruction.capture_depth(), instruction.capture_slot())),
        )
        .map(|(depth, slot)| (u32::from(depth) + 1, slot))
        .collect();
    captures.sort_unstable();
    captures.dedup();
    captures
}

/// The stores of a function's code to a local slot (depth 0) or a capture, as (depth, slot).
pub(super) fn local_and_capture_stores(function: &Function) -> Vec<(u32, u16)> {
    // `code` is the function's instructions (`Function::instructions` widens each); `wide` is an expansion of it.
    function
        .code
        .iter()
        .filter_map(|instruction| {
            if writes_local(instruction.op()) {
                Some((0, u16::try_from(instruction.local_slot()).ok()?))
            } else if instruction.op() == Op::StoreCapture {
                Some((
                    u32::from(instruction.capture_depth()) + 1,
                    instruction.capture_slot(),
                ))
            } else {
                None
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
                .get(**atom as usize)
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
            atoms.get(**atom as usize).is_some_and(|name| {
                crate::bytecode::local_name_read_by_name(name, || {
                    function.environment_atoms.contains(*atom)
                })
            })
        })
        .filter_map(|(slot, _)| u16::try_from(slot).ok())
}
