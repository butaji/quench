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
