use super::*;

/// The PC of each dynamic field read of `region`, by its field index.
pub(super) fn field_read_pcs(
    region: &crate::compiled::LoopRegion,
) -> std::collections::HashMap<usize, usize> {
    region
        .field_reads()
        .iter()
        .map(|(offset, index)| (*index, region.header as usize + *offset as usize))
        .collect()
}
