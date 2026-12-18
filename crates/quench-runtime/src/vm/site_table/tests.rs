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

#[cfg(target_os = "linux")]
#[test]
fn emptying_already_empty_entries_leaves_their_pages_unwritten() {
    let page = page_size();
    let entries_per_page = page / size_of::<u32>();
    let mut table = CacheSiteTable::<u32>::with_empty(3 * entries_per_page);
    let half = entries_per_page / 2;
    table.empty_range(half..2 * entries_per_page + half);
    assert!(table.iter().all(|entry| entry == u32::MAX));
    let base = table.base.as_ptr().cast::<u8>();
    for index in 0..3 {
        // SAFETY: the three pages lie inside the table's mapping.
        let address = unsafe { base.add(index * page) };
        assert!(!page_resident(address), "page {index} became resident");
    }
}

/// Whether the page at `address` is in memory, per `mincore`.
#[cfg(target_os = "linux")]
fn page_resident(address: *const u8) -> bool {
    let mut state = 0u8;
    // SAFETY: one page of the table's mapping, and a one-byte residency vector.
    let result = unsafe { libc::mincore(address.cast_mut().cast(), page_size(), &mut state) };
    assert_eq!(result, 0, "mincore failed");
    state & 1 != 0
}
