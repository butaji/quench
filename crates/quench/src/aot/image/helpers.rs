use super::*;

/// A Core image's stage: no bootstrap and no host operations to link, recorded in the report.
pub(super) fn core_stage(
    inputs: NativeImageInputs,
    report: &mut Value,
) -> (NativeImageInputs, Option<BitSet>) {
    report["unlinked_host_operations"] = json!(0);
    report["bootstrap"] =
        json!({"status": "not_required", "reason": "Variant::Core runs on the runtime's own host"});
    (inputs, None)
}
