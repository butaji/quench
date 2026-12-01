//! Heap and collector tests: weak references.

use super::*;

#[test]
fn weak_ref_target_is_cleared_after_collection() {
    let mut heap = Heap::new();
    let target = heap.alloc_object(plain_object());
    let target_handle = heap.weak_handle(target).unwrap();
    let reference = heap.alloc(Cell::WeakRef {
        object: Box::new(plain_object()),
        target: Some(target_handle),
    });
    let reference_root = heap.root(reference);
    heap.collect([]);
    assert!(!heap.is_live(target));
    assert!(matches!(
        heap.get(reference),
        Some(Cell::WeakRef { target: None, .. })
    ));
    assert!(heap.release_root(reference_root));
}

#[test]
fn weak_ref_owner_clears_its_handle_before_slot_reuse() {
    let mut heap = Heap::new();
    let target = heap.alloc(Cell::Error("target".into()));
    let target_slot = target.heap_index().unwrap();
    let target_handle = heap.weak_handle(target).unwrap();
    let reference = heap.alloc(Cell::WeakRef {
        object: Box::new(plain_object()),
        target: Some(target_handle),
    });
    let reference_root = heap.root(reference);

    heap.collect([]);
    assert!(heap.weak_value(target_handle).is_none());
    assert!(matches!(
        heap.get(reference),
        Some(Cell::WeakRef { target: None, .. })
    ));

    let replacement = heap.alloc(Cell::Error("replacement".into()));
    assert_eq!(replacement.heap_index(), Some(target_slot));
    assert!(matches!(
        heap.get(reference),
        Some(Cell::WeakRef { target: None, .. })
    ));
    assert!(heap.release_root(reference_root));
}

fn assert_entries_pruned(heap: &Heap, map: Value, weak_ref: Value) {
    assert!(
        matches!(heap.get(map), Some(Cell::WeakMap { entries, .. }) if entries.iter().next().is_none())
    );
    assert!(matches!(
        heap.get(weak_ref),
        Some(Cell::WeakRef { target: None, .. })
    ));
}

#[test]
fn weak_entries_of_aged_keys_and_targets_are_pruned_when_they_die() {
    for old_weak_cells in [true, false] {
        let mut heap = heap_at(PromotionAge::Second);
        let map = heap.alloc(Cell::WeakMap {
            object: Box::new(plain_object()),
            entries: Box::default(),
        });
        let weak_ref = heap.alloc(Cell::WeakRef {
            object: Box::new(plain_object()),
            target: None,
        });
        if old_weak_cells {
            heap.collect([map, weak_ref]);
        }
        let [key, value, referent] = [(); 3].map(|()| heap.alloc_object(plain_object()));
        if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(map) {
            entries.insert((key, value));
        }
        let target = heap.weak_handle(referent).unwrap();
        if let Some(Cell::WeakRef { target: slot, .. }) = heap.get_mut(weak_ref) {
            *slot = Some(target);
        }
        collect_minor(&mut heap, [map, weak_ref, key, referent]);
        assert!(
            [key, value, referent]
                .iter()
                .all(|value| heap.is_live(*value) && !heap.is_old(*value))
        );

        collect_minor(&mut heap, [map, weak_ref]);
        assert!(
            ![key, value, referent]
                .iter()
                .any(|value| heap.is_live(*value))
        );
        assert_entries_pruned(&heap, map, weak_ref);
    }
}
