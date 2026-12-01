use super::*;

/// A Core image's stage: no bootstrap and no host operations to link, recorded in the report.
pub(super) fn core_stage(
    inputs: NativeImageInputs,
    report: &mut Value,
) -> (NativeImageInputs, Option<BTreeSet<u32>>, Vec<SavedWait>) {
    report["unlinked_host_operations"] = json!(0);
    report["bootstrap"] =
        json!({"status": "not_required", "reason": "Variant::Core runs on the runtime's own host"});
    (inputs, None, Vec::new())
}

/// The heaps an image starts from: the startup snapshot's, else each saved run's.
pub(super) fn start_heaps(
    startup_held: Option<super::super::prefix::HeldOperations>,
    saved: &[SavedWait],
) -> Vec<super::super::prefix::HeldOperations> {
    match startup_held {
        Some(held) => vec![held],
        None => saved.iter().map(|wait| wait.held.clone()).collect(),
    }
}

/// The `length` initial bytes of the thread-local block `below` bytes under its end (`block`): the
/// segment's file bytes (`tls`: offset and size) where it has them, else zeros.
pub(super) fn tls_initial_bytes(
    bytes: &[u8],
    tls: (u64, u64),
    block: u64,
    below: u64,
    length: usize,
) -> Vec<u8> {
    let (tls_offset, tls_file) = tls;
    let offset = block - below;
    (0..length as u64)
        .map(|index| {
            let at = offset + index;
            if at < tls_file {
                bytes[(tls_offset + at) as usize]
            } else {
                0
            }
        })
        .collect()
}
