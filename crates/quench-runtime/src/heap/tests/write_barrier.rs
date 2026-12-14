//! Heap and collector tests: write barrier.

use super::*;

#[test]
fn minor_collection_traces_remembered_object_and_sparse_array_edges() {
    for_each_promotion_age(|heap, _| minor_collection_traces_remembered_edges(heap));
}

#[test]
fn minor_collection_keeps_records_written_into_old_records_and_frees_young_garbage() {
    for_each_promotion_age(minor_collection_keeps_records_written_into_old_records);
}

#[test]
fn records_written_twice_are_logged_once_per_cycle() {
    for_each_promotion_age(|heap, _| records_written_twice_are_logged_once(heap));
}

#[test]
fn promoted_cells_remember_their_young_children() {
    promoted_owner_remembers_its_young_child(
        |heap| heap.alloc_set(plain_object(), Default::default()),
        |heap| heap.alloc(Cell::Error("young child".into())),
        |heap, owner, child| {
            if let Some(entries) = heap.set_entries_mut(owner) {
                // The set is only traced, never searched, so the key hash is immaterial.
                entries.push(child, 0);
            }
        },
    );
}

#[test]
fn promoted_object_records_remember_their_young_children() {
    promoted_owner_remembers_its_young_child(
        |heap| heap.alloc_object(plain_object()),
        |heap| heap.alloc_object(plain_object()),
        |heap, owner, child| {
            heap.object_mutation(owner)
                .unwrap()
                .set_inline_property(0, child)
        },
    );
}

#[test]
fn promoted_array_records_remember_their_young_string_elements() {
    promoted_owner_remembers_its_young_child(
        |heap| heap.alloc_array(ArrayObject::new(plain_object(), vec![Value::UNDEFINED])),
        |heap| heap.alloc_string("young element".into()),
        |heap, owner, child| {
            heap.array_elements_mut(owner)
                .unwrap()
                .make_mut()
                .set(0, child)
        },
    );
}

#[test]
fn old_owners_stay_remembered_until_their_aged_children_are_promoted_or_freed() {
    let mut heap = heap_at(PromotionAge::Second);
    let [keeper, dropper] = [(); 2].map(|()| heap.alloc_object(plain_object()));
    heap.collect([keeper, dropper]);
    let [kept, dropped] = [(); 2].map(|()| heap.alloc_object(plain_object()));
    heap.object_mutation(keeper)
        .unwrap()
        .set_inline_property(0, kept);
    heap.object_mutation(dropper)
        .unwrap()
        .set_inline_property(0, dropped);
    collect_minor(&mut heap, [keeper, dropper]);
    assert!(heap.is_live(kept) && heap.is_live(dropped));
    assert_eq!(
        remembered_owners(&heap),
        2,
        "both owners hold an aged child"
    );

    heap.object_mutation(dropper)
        .unwrap()
        .set_inline_property(0, Value::UNDEFINED);
    collect_minor(&mut heap, [keeper, dropper]);
    assert!(heap.is_live(kept) && heap.is_old(kept));
    assert!(
        !heap.is_live(dropped),
        "an aged child no owner holds dies at a minor collection"
    );
    assert!(heap.is_old(keeper) && heap.is_old(dropper));
    // The keeper, not written since it was carried, is dropped; the written dropper and the
    // promoted child are carried once more, and nothing after a minor with no writes.
    assert!(!heap.carried_owners.contains(&keeper));
    collect_minor(&mut heap, [keeper, dropper]);
    assert!(heap.is_live(kept) && heap.is_old(kept));
    assert_eq!(remembered_owners(&heap), 0);
}
