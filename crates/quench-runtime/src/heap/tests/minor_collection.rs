//! Heap and collector tests: minor collection.

use super::*;

#[test]
fn aged_survivors_die_at_the_next_minor_collection_or_become_old() {
    let mut heap = heap_at(PromotionAge::Second);
    let allocate = |heap: &mut Heap| {
        let cell = heap.alloc(Cell::Error("aged".into()));
        let object = heap.alloc_object(plain_object());
        assert!(cell.legacy_heap_index().is_some() && object.direct_object_index().is_some());
        [cell, object]
    };
    let dying = allocate(&mut heap);
    let surviving = allocate(&mut heap);
    collect_minor(&mut heap, dying.into_iter().chain(surviving));
    for value in dying.into_iter().chain(surviving) {
        assert!(
            heap.is_live(value) && !heap.is_old(value),
            "{value:?} survives young"
        );
    }
    collect_minor(&mut heap, surviving);
    for value in dying {
        assert!(!heap.is_live(value), "{value:?} dies young");
    }
    for value in surviving {
        assert!(
            heap.is_live(value) && heap.is_old(value),
            "{value:?} survives old"
        );
    }
    // Old, they outlive minor collections.
    collect_minor(&mut heap, []);
    assert!(surviving.iter().all(|value| heap.is_live(*value)));
    heap.collect([]);
    assert!(surviving.iter().all(|value| !heap.is_live(*value)));
}

#[test]
fn full_collection_promotes_aged_survivors() {
    let mut heap = heap_at(PromotionAge::Second);
    let cell = heap.alloc(Cell::Error("aged".into()));
    let object = heap.alloc_object(plain_object());
    collect_minor(&mut heap, [cell, object]);
    heap.collect([cell, object]);
    assert!(heap.is_old(cell) && heap.is_old(object));
    assert!(heap.young.count() == 0 && heap.aged.iter().all(|ages| *ages == 0));
    collect_minor(&mut heap, []);
    assert!(
        heap.is_live(cell) && heap.is_live(object),
        "old survivors outlive minor collections"
    );
}

#[test]
fn promotion_age_may_change_between_minor_collections() {
    for (first, second) in [
        (PromotionAge::Second, PromotionAge::First),
        (PromotionAge::First, PromotionAge::Second),
    ] {
        let mut heap = heap_at(first);
        let [dying, surviving] = [(); 2].map(|()| heap.alloc_object(plain_object()));
        let cell = heap.alloc(Cell::Error("survivor".into()));
        collect_minor(&mut heap, [dying, surviving, cell]);
        heap.set_promotion_age_for_test(second);
        collect_minor(&mut heap, [surviving, cell]);
        assert!(!heap.is_live(dying) || !first.ages());
        assert!(heap.is_live(surviving) && heap.is_live(cell));
        assert!(heap.is_old(surviving) && heap.is_old(cell));
    }
}

#[test]
fn restored_sparse_slot_marks_survive_minor_and_full_collection() {
    for count in [
        0,
        1,
        u64::BITS as usize,
        u64::BITS as usize + 1,
        SLOTS_PER_SLAB + 1,
    ] {
        let mut heap = Heap::new();
        let cells: Vec<_> = (0..count)
            .map(|index| heap.alloc(Cell::Error(index.to_string())))
            .collect();
        // Alternating retained slots exercise both bits at word/slab boundaries.
        let retained: Vec<_> = cells.iter().step_by(2).copied().collect();
        heap.collect(retained.iter().copied());
        let mut writer = crate::snapshot::Writer::new();
        heap.write_snapshot(&mut writer).unwrap();
        let bytes = writer.finish();
        let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
        let mut restored = Heap::read_snapshot(&mut reader, MemoryPolicy::default()).unwrap();
        reader.finish().unwrap();
        for (index, &cell) in cells.iter().enumerate() {
            assert_eq!(restored.is_live(cell), index % 2 == 0);
            if index % 2 == 0 {
                assert!(restored.is_old(cell));
            }
        }
        collect_minor(&mut restored, []);
        assert!(retained.iter().all(|&cell| restored.is_live(cell)));
        restored.collect([]);
        assert!(retained.iter().all(|&cell| !restored.is_live(cell)));
    }
}

#[test]
fn snapshots_restore_aged_survivors_as_old() {
    let mut heap = heap_at(PromotionAge::Second);
    let cell = heap.alloc(Cell::Error("aged".into()));
    let object = heap.alloc_object(plain_object());
    collect_minor(&mut heap, [cell, object]);
    let mut writer = crate::snapshot::Writer::new();
    heap.write_snapshot(&mut writer).unwrap();
    let bytes = writer.finish();
    let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
    let mut restored = Heap::read_snapshot(&mut reader, MemoryPolicy::default()).unwrap();
    restored.set_promotion_age_for_test(PromotionAge::Second);
    assert!(restored.is_old(cell) && restored.is_old(object));
    collect_minor(&mut restored, []);
    assert!(restored.is_live(cell) && restored.is_live(object));
    // The original's aged survivors still die young.
    collect_minor(&mut heap, []);
    assert!(!heap.is_live(cell) && !heap.is_live(object));
}

#[test]
fn reclaimable_programs_make_a_full_collection_due_as_old_growth() {
    for policy in crate::MemoryPolicy::ALL {
        let mut heap = Heap::new();
        heap.set_memory_policy(policy);
        collect_minor(&mut heap, []);
        assert!(!heap.should_full_collect());
        let growth = heap.pacing().minimum_program_growth;
        heap.charge_reclaimable_program(growth);
        assert!(heap.should_full_collect());
        heap.collect_with_object_roots([], |_, _, _, _, _| {}, None, None, true);
        assert!(!heap.should_full_collect());
    }
}

#[test]
fn a_dropped_acyclic_old_structure_is_freed_by_the_next_minor_collection_under_counts() {
    let mut heap = Heap::new();
    heap.register_property_shape(1, 2, None);
    heap.set_rc(true);
    let root = heap.alloc_object_pair(Value::NULL, 1, Value::NULL, Value::NULL);
    let mut chain = Vec::new();
    let mut owner = root;
    for _ in 0..50 {
        let node = heap.alloc_object_pair(Value::NULL, 1, Value::NULL, Value::NULL);
        heap.property_set(owner, 0, node);
        chain.push(node);
        owner = node;
    }
    // A second edge into the chain's middle, from a node that stays.
    let keeper = heap.alloc_object_pair(Value::NULL, 1, Value::NULL, Value::NULL);
    heap.property_set(root, 1, keeper);
    heap.property_set(keeper, 0, chain[40]);
    heap.collect([root]);
    assert!(heap.rc_mismatches().is_empty());
    heap.property_set(root, 0, Value::NULL);
    collect_minor(&mut heap, [root]);
    assert!(heap.rc_mismatches().is_empty());
    for (index, &node) in chain.iter().enumerate() {
        assert_eq!(heap.is_live(node), index >= 40, "node {index}");
    }
    assert!(heap.is_live(root) && heap.is_live(keeper));
    // A zero-count record a root names stays.
    heap.property_set(keeper, 0, Value::NULL);
    collect_minor(&mut heap, [root, chain[45]]);
    assert!(heap.is_live(chain[45]) && heap.is_live(chain[49]) && !heap.is_live(chain[40]));
    assert!(heap.rc_mismatches().is_empty());
    collect_minor(&mut heap, [root]);
    assert!(chain.iter().all(|&node| !heap.is_live(node)));
    assert!(heap.rc_mismatches().is_empty());
}
