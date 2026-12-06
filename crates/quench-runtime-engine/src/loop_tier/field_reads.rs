use super::*;

/// The PC of each dynamic field read of `region`, by its field index: a flat table over
/// `region.fields`, where a field no read of the region takes holds `None`.
pub(super) fn field_read_pcs(region: &crate::compiled::LoopRegion) -> Vec<Option<usize>> {
    let mut pcs = vec![None; region.fields.len()];
    for (offset, index) in region.field_reads() {
        if let Some(pc) = pcs.get_mut(*index) {
            *pc = Some(region.header as usize + *offset as usize);
        }
    }
    pcs
}
