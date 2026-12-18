use super::*;

#[test]
fn empty_entries_read_back_and_growth_keeps_recorded_entries() {
    let mut table = CacheSiteTable::<u32>::with_empty(3);
    assert!(table.iter().all(|entry| entry == u32::MAX));
    table.set(1, 7);
    table.extend_empty(MAPPING_GRANULE_BYTES);
    assert_eq!(table.get(1), 7);
    assert_eq!(table.get(MAPPING_GRANULE_BYTES), u32::MAX);
    table.set(MAPPING_GRANULE_BYTES, 0);
    table.reset();
    assert!(table.iter().all(|entry| entry == u32::MAX));
    table.clear();
    assert_eq!(table.len(), 0);
}
