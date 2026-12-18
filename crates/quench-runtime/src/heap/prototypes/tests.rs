use super::*;

#[test]
fn overflow_addresses_are_distinct_across_directories_and_chunks() {
    for (page, expected) in TABLE.iter().enumerate() {
        for slot in 0..FANOUT {
            let base = (page * FANOUT + slot) * CHUNK_ENTRIES;
            for offset in [0, CHUNK_ENTRIES - 1] {
                let (root, chunk, entry) = locate(base + offset);
                assert!(std::ptr::eq(root, expected));
                assert_eq!((chunk, entry), (slot, offset));
            }
        }
    }
}
