//! Heap and collector tests: weak map activation.

use super::*;

#[test]
fn minor_collection_handles_old_weak_maps_and_weak_refs() {
    for_each_promotion_age(|heap, _| minor_collection_handles_old_weak_cells(heap));
}

#[test]
fn weak_map_with_live_key_does_not_activate_an_unreachable_map() {
    let mut heap = Heap::new();
    let key = heap.alloc_object(plain_object());
    let value = heap.alloc_object(plain_object());
    let mut entries = WeakMapEntries::default();
    entries.insert((key, value));
    let map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::new(entries),
    });
    heap.collect([key]);
    assert!(heap.is_live(key));
    assert!(!heap.is_live(map));
    assert!(!heap.is_live(value));
}

#[test]
fn weak_map_cycles_do_not_bootstrap_unreachable_keys() {
    let mut heap = Heap::new();
    let left = heap.alloc_object(plain_object());
    let right = heap.alloc_object(plain_object());
    let mut entries = WeakMapEntries::default();
    entries.insert((left, right));
    entries.insert((right, left));
    let map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::new(entries),
    });
    heap.collect([map]);
    assert!(heap.is_live(map));
    assert!(!heap.is_live(left));
    assert!(!heap.is_live(right));
    assert!(
        matches!(heap.get(map), Some(Cell::WeakMap { entries, .. }) if entries.iter().next().is_none())
    );
}

#[test]
fn weak_map_activation_observes_keys_marked_before_and_after_the_map() {
    for keys_first in [false, true] {
        let mut heap = Heap::new();
        let outer_key = heap.alloc_object(plain_object());
        let inner_key = heap.alloc_object(plain_object());
        let value = heap.alloc_object(plain_object());
        let mut inner_entries = WeakMapEntries::default();
        inner_entries.insert((inner_key, value));
        let inner = heap.alloc(Cell::WeakMap {
            object: Box::new(plain_object()),
            entries: Box::new(inner_entries),
        });
        let mut outer_entries = WeakMapEntries::default();
        outer_entries.insert((outer_key, inner));
        let outer = heap.alloc(Cell::WeakMap {
            object: Box::new(plain_object()),
            entries: Box::new(outer_entries),
        });
        let roots = if keys_first {
            [outer, outer_key, inner_key]
        } else {
            [outer_key, inner_key, outer]
        };
        heap.collect(roots);
        assert!(heap.is_live(inner));
        assert!(heap.is_live(value));
        heap.collect([outer, outer_key]);
        assert!(heap.is_live(inner));
        assert!(!heap.is_live(inner_key));
        assert!(!heap.is_live(value));
        heap.collect([outer]);
        assert!(!heap.is_live(inner));
    }
}
