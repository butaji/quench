//! Heap and collector tests: slab and identity.

use super::*;
use crate::heap::mutation::Integrity;

#[test]
fn forged_heap_indices_are_rejected_at_the_access_boundary() {
    let mut heap = Heap::new();
    assert!(!heap.is_live(Value::heap(99_999)));
    assert!(heap.get_mut(Value::heap(99_999)).is_none());
}

#[test]
fn object_space_identity_does_not_alias_legacy_slot_identity() {
    let mut heap = Heap::new();
    let map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::default(),
    });
    let key = heap.alloc_object(plain_object());
    let value = heap.alloc_object(plain_object());

    assert_eq!(map.legacy_heap_index(), Some(0));
    assert_eq!(key.direct_object_index(), Some(0));
    assert_ne!(map, key);

    if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(map) {
        entries.insert((key, value));
    }
    heap.collect([map, key]);
    assert!(heap.is_live(map));
    assert!(heap.is_live(key));
    assert!(heap.is_live(value));

    heap.collect([map]);
    assert!(heap.is_live(map));
    assert!(!heap.is_live(key));
    assert!(!heap.is_live(value));
    assert!(
        matches!(heap.get(map), Some(Cell::WeakMap { entries, .. }) if entries.iter().next().is_none())
    );
}

#[test]
fn slab_local_free_bitmap_reuses_slots_across_slab_boundaries() {
    let mut heap = Heap::new();
    let slot_count = super::super::slots::SLOTS_PER_SLAB + 2;
    for _ in 0..slot_count {
        heap.alloc(Cell::Error("temporary".into()));
    }

    assert_eq!(heap.collect([]), []);
    assert_eq!(heap.free_slots(), slot_count);

    let first = heap.alloc(Cell::Error("first".into()));
    let second = heap.alloc(Cell::Error("second".into()));
    let third = heap.alloc(Cell::Error("third".into()));
    assert_eq!(first.heap_index(), Some((slot_count - 1) as u32));
    assert_eq!(second.heap_index(), Some((slot_count - 2) as u32));
    assert_eq!(third.heap_index(), Some((slot_count - 3) as u32));
    assert_eq!(heap.free_slots(), slot_count - 3);
}

#[test]
fn object_integrity_metadata_survives_collection() {
    let mut heap = Heap::new();
    let object = heap.alloc_object(plain_object());
    if let Some(mut data) = heap.object_mutation(object) {
        data.set_integrity(Integrity::Extensible(false));
        data.set_integrity(Integrity::Frozen(true));
    }
    let garbage = (0..512)
        .map(|_| heap.alloc(Cell::Error("garbage".into())))
        .collect::<Vec<_>>();
    heap.collect([object]);
    assert!(
        heap.object_record(object)
            .is_some_and(|data| {
                !data.is_extensible(&heap.extras_arena) && data.is_frozen(&heap.extras_arena)
            })
    );
    assert!(garbage.iter().all(|value| !heap.is_live(*value)));
}

#[test]
fn unfilled_object_records_only_the_values_that_fill_it() {
    use crate::typed_ir::{Type, TypeOfValue};
    let mut heap = Heap::new();
    heap.track_slot_representations(&[(0, None), (1, None)]);
    let header = crate::heap::InlineObjectHeader::of(Value::NULL, 1);
    let object = heap.alloc_unfilled_object_under_flagged_prototype(header);
    assert_eq!(heap.slot_type(1, 0), Type::NEVER);
    heap.fill_new_object_slot(object, 0, Value::NULL);
    assert_eq!(heap.slot_type(1, 0), Type::immediate(Value::NULL));
    assert_eq!(heap.unrepresented_slots(), 0);
    assert_eq!(
        heap.property_get(heap.object(object).unwrap(), 0),
        Some(Value::NULL)
    );
}

#[test]
fn sweeping_dead_records_reclaims_extras_and_rare_slots() {
    let mut heap = Heap::new();
    let baseline_rare = heap.extras_arena.rare.slots().iter().flatten().count();
    let rare_object = |heap: &mut Heap| {
        let mut obj = plain_object();
        obj.set_boxed_primitive(&mut heap.extras_arena, &mut heap.element_arena, Value::NULL);
        obj
    };
    heap.alloc_function_with_realm(
        FunctionRecord::new(plain_object(), FunctionKind::User(crate::vm::ProgramId::MAIN, 0), Value::NULL),
        Value::NULL,
    );
    let p_obj = rare_object(&mut heap);
    let p_rec = PromiseRecord::pending(&mut heap.promise_rare, None.into());
    heap.alloc_promise(PromiseCell::new(p_obj, p_rec));
    let i_obj = rare_object(&mut heap);
    heap.alloc_iterator(IteratorRecord::new(i_obj, Value::NULL, IteratorKind::Array.code(), IteratorExt::default()));
    let c_obj = rare_object(&mut heap);
    heap.alloc_map(
        c_obj,
        super::super::collection_entries::ArenaEntries::default(),
    );
    assert_eq!(heap.extras_arena.rare.slots().iter().flatten().count(), baseline_rare + 4);

    heap.collect([]);
    assert_eq!(heap.extras_arena.rare.slots().iter().flatten().count(), baseline_rare);
}

