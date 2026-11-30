use super::{FreeSlotBitmap, SLOTS_PER_SLAB};

#[test]
fn free_slot_bitmap_pops_offsets_in_stack_order() {
    let mut free = FreeSlotBitmap::default();
    let offsets = [0, 63, 64, 1023, 1024, SLOTS_PER_SLAB - 1];
    for offset in offsets {
        free.insert(offset);
    }

    assert_eq!(free.len(), offsets.len());
    for offset in offsets.into_iter().rev() {
        assert_eq!(free.pop(), Some(offset as u16));
    }
    assert!(free.is_empty());
    assert_eq!(free.pop(), None);
}

#[test]
fn free_slot_bitmap_merges_disjoint_sweep_results() {
    let mut early = FreeSlotBitmap::default();
    early.insert(0);
    early.insert(64);

    let mut late = FreeSlotBitmap::default();
    late.insert(SLOTS_PER_SLAB - 1);

    early.merge(&late);
    assert_eq!(early.len(), 3);
    assert_eq!(early.pop(), Some((SLOTS_PER_SLAB - 1) as u16));
    assert_eq!(early.pop(), Some(64));
    assert_eq!(early.pop(), Some(0));
    assert!(early.is_empty());
}
