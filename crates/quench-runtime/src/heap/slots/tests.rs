use super::{FreeSlotBitmap, SLOTS_PER_SLAB};
#[cfg(unix)]
use super::{FREE_SLOT_WORDS, Slot, SlotArena};
#[cfg(unix)]
use crate::heap::{Cell, Heap};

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

#[cfg(unix)]
fn full_free_bitmap() -> FreeSlotBitmap {
    let mut bitmap = FreeSlotBitmap::default();
    for word in 0..FREE_SLOT_WORDS {
        bitmap.insert_word(word, u64::MAX);
    }
    bitmap
}

#[cfg(unix)]
#[test]
fn slot_arena_decommits_empty_slabs_safely_and_recommits_on_reuse() {
    let mut arena = SlotArena::default();
    let total = SLOTS_PER_SLAB * 3 + 5;
    for _ in 0..total {
        arena.push(Slot { cell: None });
    }
    let mut partial = FreeSlotBitmap::default();
    partial.insert(0);
    let free_by_slab = [full_free_bitmap(), full_free_bitmap(), full_free_bitmap(), partial];
    let mut free_slabs = vec![0, 1, 2, 3];

    arena.return_free_pages(&free_by_slab, &mut free_slabs);
    assert!(arena.is_slab_decommitted(0));
    assert!(arena.is_slab_decommitted(1));
    assert!(!arena.is_slab_decommitted(2));
    assert!(!arena.is_slab_decommitted(3));
    assert_eq!(free_slabs.last().copied(), Some(3));
    assert_eq!(arena.iter().count(), total);
    assert!(arena.iter().all(|slot| slot.cell.is_none()));
    let active_slabs: Vec<(usize, usize)> = arena
        .slabs_mut()
        .map(|(base, slice)| (base / SLOTS_PER_SLAB, slice.len()))
        .collect();
    assert_eq!(active_slabs, vec![(2, SLOTS_PER_SLAB), (3, 5)]);
    assert!(arena.get_mut(0).is_none());
    assert!(arena.get_two_mut(0, SLOTS_PER_SLAB + 1).is_none());
    assert!(unsafe { arena.get_unchecked(0) }.cell.is_none());
    assert!(arena.is_slab_decommitted(0));
    assert!(arena.is_slab_decommitted(1));

    arena.recommit_slab(0);
    arena.recommit_slab(1);
    let (a, b) = arena.get_two_mut(0, SLOTS_PER_SLAB + 1).unwrap();
    assert!(a.cell.is_none());
    assert!(b.cell.is_none());
    assert!(!arena.is_slab_decommitted(0));
    assert!(!arena.is_slab_decommitted(1));

    arena.return_free_pages(&free_by_slab, &mut free_slabs);
    assert!(arena.is_slab_decommitted(0));
    arena.clear();
    assert_eq!(arena.len(), 0);
}

#[cfg(unix)]
#[test]
fn heap_full_gc_reclaims_empty_slot_slabs_and_reallocates() {
    let mut heap = Heap::new();
    let count = SLOTS_PER_SLAB * 3 + 4;
    for byte in 0..count {
        let cell = Cell::WasmV128([byte as u8; crate::wasm::V128_BYTES]);
        heap.alloc_in_slot(cell, false);
    }
    heap.collect(std::iter::empty());
    assert_eq!(heap.occupied_slots(), 0);
    assert_eq!(heap.free_slots(), count);

    for byte in 0..count {
        let cell = Cell::WasmV128([(byte as u8).wrapping_add(1); crate::wasm::V128_BYTES]);
        let val = heap.alloc_in_slot(cell, false);
        assert!(val.heap_index().is_some());
    }
    assert_eq!(heap.occupied_slots(), count);
}
