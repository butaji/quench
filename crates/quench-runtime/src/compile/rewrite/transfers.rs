use super::*;

/// The transfer masks of `function`'s code, computed into the scratch buffer; `None` (the buffer
/// recycled) where the code has no transfer masks.
pub(super) fn fresh_transfers(
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
    scratch: &mut CompileScratch,
) -> Option<Vec<(RegisterSet, RegisterSet)>> {
    let mut transfers = std::mem::take(&mut scratch.liveness.transfers);
    if !liveness::buffers::transfers_into(
        function,
        methods,
        field_sites,
        superinstructions,
        &mut transfers,
    ) {
        scratch.liveness.recycle_transfers(transfers);
        return None;
    }
    Some(transfers)
}

/// Re-derives the transfer masks of the instructions at `changed`, which were rewritten in place.
pub(super) fn update_transfers(
    transfers: &mut [(RegisterSet, RegisterSet)],
    changed: &[usize],
    function: &BcFunction,
    methods: &(impl liveness::MethodArguments + ?Sized),
    field_sites: &[FieldSite],
    superinstructions: &[Superinstruction],
) {
    for &pc in changed {
        let instruction = function.widened(function.code[pc]);
        transfers[pc] = liveness::transfer(instruction, methods, field_sites, superinstructions);
    }
}
