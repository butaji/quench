//! Heap and collector tests: weak map values.

use super::*;

#[test]
fn weak_map_values_follow_ephemeron_key_reachability() {
    let mut heap = Heap::new();
    let weak_map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::default(),
    });
    let key = heap.alloc_object(plain_object());
    let value = heap.alloc(Cell::Error("value".into()));
    if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(weak_map) {
        entries.insert((key, value));
    }
    let map_root = heap.root(weak_map);
    let key_root = heap.root(key);
    heap.collect([]);
    assert!(heap.is_live(key));
    assert!(heap.is_live(value));
    assert!(heap.release_root(key_root));
    heap.collect([]);
    assert!(!heap.is_live(key));
    assert!(!heap.is_live(value));
    assert!(heap.release_root(map_root));
}

#[test]
fn weak_map_array_keys_follow_direct_record_liveness() {
    let mut heap = Heap::new();
    let weak_map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::default(),
    });
    let key = heap.alloc_array(ArrayObject::new(plain_object(), Vec::new()));
    let value = heap.alloc(Cell::Error("value".into()));
    assert!(key.direct_array_index().is_some());
    if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(weak_map) {
        entries.insert((key, value));
    }

    let map_root = heap.root(weak_map);
    let key_root = heap.root(key);
    heap.collect([]);
    assert!(heap.is_live(key));
    assert!(heap.is_live(value));

    assert!(heap.release_root(key_root));
    heap.collect([]);
    assert!(!heap.is_live(key));
    assert!(!heap.is_live(value));
    assert!(matches!(
        heap.get(weak_map),
        Some(Cell::WeakMap { entries, .. }) if entries.iter().next().is_none()
    ));
    assert!(heap.release_root(map_root));
}

#[test]
fn weak_map_pending_fan_in_releases_every_value_and_resets_between_collections() {
    let mut heap = Heap::new();
    let key = heap.alloc_object(plain_object());
    let mut maps = Vec::new();
    let mut values = Vec::new();
    for _ in 0..3 {
        let value = heap.alloc_object(plain_object());
        let mut entries = WeakMapEntries::default();
        entries.insert((key, value));
        maps.push(heap.alloc(Cell::WeakMap {
            object: Box::new(plain_object()),
            entries: Box::new(entries),
        }));
        values.push(value);
    }
    heap.collect(std::iter::once(key).chain(maps.iter().copied()));
    assert!(values.iter().all(|value| heap.is_live(*value)));
    heap.collect(maps.iter().copied());
    assert!(!heap.is_live(key));
    assert!(values.iter().all(|value| !heap.is_live(*value)));
    assert!(maps.iter().all(|map| heap.is_live(*map)));
}

#[test]
fn ephemeron_values_of_young_rooted_keys_survive_until_promoted() {
    for old_map in [true, false] {
        let mut heap = heap_at(PromotionAge::Second);
        let map = heap.alloc(Cell::WeakMap {
            object: Box::new(plain_object()),
            entries: Box::default(),
        });
        if old_map {
            heap.collect([map]);
        }
        let [key, value] = [(); 2].map(|()| heap.alloc_object(plain_object()));
        if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(map) {
            entries.insert((key, value));
        }
        for _ in 0..=PromotionAge::Second.minors() {
            collect_minor(&mut heap, [map, key]);
            assert!(heap.is_live(value), "the key keeps its value");
        }
        assert!(heap.is_old(key) && heap.is_old(value));
        heap.collect([map]);
        assert!(!heap.is_live(key) && !heap.is_live(value));
    }
}
