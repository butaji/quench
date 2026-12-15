use super::*;

/// The transfer masks of `function`'s code, computed into the scratch buffer; `None` (the buffer
/// recycled) where the code has no transfer masks.
pub(super) fn fresh_transfers(
    cx: &mut RewriteCx<'_, '_, impl liveness::MethodArguments + ?Sized>,
) -> Option<Vec<(RegisterSet, RegisterSet)>> {
    let mut transfers = std::mem::take(&mut cx.scratch.transfers);
    if !liveness::buffers::transfers_into(
        cx.function,
        cx.methods,
        cx.field_sites.as_slice(),
        cx.superinstructions.as_slice(),
        &mut transfers,
    ) {
        cx.scratch.recycle_transfers(transfers);
        return None;
    }
    Some(transfers)
}
