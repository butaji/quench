use super::*;
use std::rc::Rc;
mod direct_array_records;
mod environment_slots;
mod finalization_registry;
mod memory_census;
mod minor_collection;
mod shape_readers;
mod slab_and_identity;
mod symbols_and_strings;
mod wasm_and_gc_refs;
mod weak_map_activation;
mod weak_map_values;
mod weak_references;
mod write_barrier;

mod parallel;

fn plain_object() -> Object {
    Object::new(Value::NULL)
}

/// An array of `values` with a backing of its own in the heap's element arena.
fn new_array(heap: &mut Heap, values: &[Value]) -> Value {
    let elements = ArrayElements::from_slice(&mut heap.element_arena, values);
    heap.alloc_new_array(plain_object(), elements)
}

/// Writes `value` at `index` of the array `array`'s backing, as an element store does.
fn set_element(heap: &mut Heap, array: Value, index: usize, value: Value) {
    let (elements, arena) = heap.array_elements_and_arena(array).unwrap();
    elements.make_mut(arena).set(arena, index, value);
}

fn collect_minor(heap: &mut Heap, roots: impl IntoIterator<Item = Value>) -> Vec<(Value, Value)> {
    heap.collect_with_object_roots(roots, |_, _, _, _, _| {}, None, None, false)
}

/// A heap whose minor collections promote at `age`.
fn heap_at(age: PromotionAge) -> Heap {
    let mut heap = Heap::new();
    heap.set_promotion_age_for_test(age);
    heap
}

/// Runs `scenario` on a heap of each promotion age.
fn for_each_promotion_age(mut scenario: impl FnMut(&mut Heap, PromotionAge)) {
    for age in PromotionAge::ALL {
        scenario(&mut heap_at(age), age);
    }
}

fn minor_collection_traces_remembered_edges(heap: &mut Heap) {
    let owner = new_array(heap, &[Value::UNDEFINED]);
    let sparse = new_array(heap, &[]);
    heap.collect([owner, sparse]);

    let child = heap.alloc(Cell::Error("dense child".into()));
    set_element(heap, owner, 0, child);
    let sparse_child = heap.alloc(Cell::Error("sparse child".into()));
    let sparse_index = MAX_DENSE_ARRAY_HOLE_LENGTH + 1;
    heap.sparse_set(sparse, sparse_index, sparse_child);
    let garbage = heap.alloc(Cell::Error("unreachable young".into()));

    collect_minor(heap, [owner, sparse]);
    assert!(heap.get(child).is_some());
    assert_eq!(heap.sparse_get(sparse, sparse_index), Some(sparse_child));
    assert!(heap.get(sparse_child).is_some());
    assert!(heap.get(garbage).is_none());

    set_element(heap, owner, 0, Value::UNDEFINED);
    heap.collect([owner, sparse]);
    assert!(heap.get(child).is_none());
}

fn minor_collection_handles_old_weak_cells(heap: &mut Heap) {
    let old_key = heap.alloc_object(plain_object());
    let old_value = heap.alloc_object(plain_object());
    let mut entries = WeakMapEntries::default();
    entries.insert((old_key, old_value));
    let map = heap.alloc(Cell::WeakMap {
        object: Box::new(plain_object()),
        entries: Box::new(entries),
    });
    let weak_ref = heap.alloc(Cell::WeakRef {
        object: Box::new(plain_object()),
        target: None,
    });
    heap.collect([map, old_key, weak_ref]);

    let key = heap.alloc_object(plain_object());
    let value = heap.alloc_object(plain_object());
    if let Some(Cell::WeakMap { entries, .. }) = heap.get_mut(map) {
        entries.insert((key, value));
    }
    let referent = heap.alloc_object(plain_object());
    let target = heap.weak_handle(referent).unwrap();
    if let Some(Cell::WeakRef { target: slot, .. }) = heap.get_mut(weak_ref) {
        *slot = Some(target);
    }

    collect_minor(heap, [map, key, weak_ref]);
    assert!(heap.is_live(value));
    assert!(matches!(
        heap.get(weak_ref),
        Some(Cell::WeakRef { target: None, .. })
    ));
    assert!(!heap.is_live(referent));

    heap.collect([map, weak_ref]);
    assert!(!heap.is_live(key));
    assert!(!heap.is_live(value));
    assert!(!heap.is_live(old_key));
    assert!(!heap.is_live(old_value));
}

fn assert_unreferenced_old_owner_dies_at_full(
    heap: &mut Heap,
    owner: Value,
    array: Value,
    child: Value,
) {
    // An old record that loses its last reference survives minors and dies at a full one.
    heap.object_mutation(owner)
        .unwrap()
        .set_inline_property(0, Value::UNDEFINED);
    collect_minor(heap, [owner, array]);
    assert!(heap.is_live(child));
    heap.collect([owner, array]);
    assert!(!heap.is_live(child));
}

fn minor_collection_keeps_records_written_into_old_records(heap: &mut Heap, age: PromotionAge) {
    let owner = heap.alloc_object(plain_object());
    let array = new_array(heap, &[Value::UNDEFINED]);
    assert!(owner.direct_object_index().is_some());
    assert!(array.direct_array_index().is_some());
    heap.collect([owner, array]);
    assert!(heap.is_old(owner) && heap.is_old(array));

    // Young records reachable only through stores into old records.
    let child = heap.alloc_object(plain_object());
    heap.object_mutation(owner)
        .unwrap()
        .set_inline_property(0, child);
    let element = heap.alloc_object(plain_object());
    set_element(heap, array, 0, element);
    let garbage = heap.alloc_object(plain_object());
    // The barrier logged both owners, so they are young until the minor traces them.
    assert!(!heap.is_old(owner) && !heap.is_old(array));

    collect_minor(heap, [owner, array]);
    assert!(heap.is_live(child) && heap.is_old(child) != age.ages());
    assert!(heap.is_live(element) && heap.is_old(element) != age.ages());
    assert!(!heap.is_live(garbage));
    // Owners stay old; those of what may stay young are carried to the next minor collection.
    assert!(heap.is_old(owner) && heap.is_old(array));
    assert_eq!(heap.carried_owners.len(), if age.ages() { 2 } else { 0 });
    if age.ages() {
        collect_minor(heap, [owner, array]);
        assert!(heap.is_old(child) && heap.is_old(element));
        assert!(heap.is_old(owner) && heap.is_old(array));
    }

    assert_unreferenced_old_owner_dies_at_full(heap, owner, array, child);
    assert!(heap.is_live(element));
}

fn records_written_twice_are_logged_once(heap: &mut Heap) {
    let owner = heap.alloc_object(plain_object());
    heap.collect([owner]);
    for value in 0..4 {
        heap.object_mutation(owner)
            .unwrap()
            .set_inline_property(0, Value::number(f64::from(value)));
    }
    assert_eq!(heap.object_records.remembered_count(), 1);
    collect_minor(heap, [owner]);
    assert_eq!(heap.object_records.remembered_count(), 0);
    assert!(heap.is_old(owner));
}

fn anyref_storage() -> wasmparser::StorageType {
    wasmparser::StorageType::Val(wasmparser::ValType::Ref(wasmparser::RefType::ANYREF))
}

/// A struct of an i8 then an anyref; `described` gives it a descriptor, which is the declaration
/// itself (module index 0), so the layout ends with a descriptor word.
fn i8_anyref_struct(described: bool) -> wasmparser::SubType {
    wasmparser::SubType {
        is_final: true,
        supertype_idx: None,
        composite_type: wasmparser::CompositeType {
            inner: wasmparser::CompositeInnerType::Struct(wasmparser::StructType {
                fields: Box::new([
                    wasmparser::FieldType {
                        element_type: wasmparser::StorageType::I8,
                        mutable: true,
                    },
                    wasmparser::FieldType {
                        element_type: anyref_storage(),
                        mutable: false,
                    },
                ]),
            }),
            shared: false,
            descriptor_idx: if described {
                wasmparser::PackedIndex::from_module_index(0)
            } else {
                None
            },
            describes_idx: None,
        },
    }
}

/// The owners remembered for the next minor collection, of every family these tests use.
/// The old owners the next minor collection traces: those the barriers logged, and those the
/// last minor collection carried (`Heap::carried_owners`).
fn remembered_owners(heap: &Heap) -> usize {
    heap.remembered.len()
        + heap.object_records.remembered_count()
        + heap.array_records.remembered_count()
        + heap.carried_owners.len()
}

/// An aged `owner` takes a young `child` past the barrier, which logs only old owners; the
/// minor collection that promotes the owner remembers it, so the next one keeps the child,
/// which only the owner reaches, and promotes it.
fn promoted_owner_remembers_its_young_child(
    owner: impl FnOnce(&mut Heap) -> Value,
    child: impl FnOnce(&mut Heap) -> Value,
    store: impl FnOnce(&mut Heap, Value, Value),
) {
    let mut heap = heap_at(PromotionAge::Second);
    let owner = owner(&mut heap);
    collect_minor(&mut heap, [owner]);
    assert!(heap.is_live(owner) && !heap.is_old(owner));
    let child = child(&mut heap);
    store(&mut heap, owner, child);
    assert_eq!(
        remembered_owners(&heap),
        0,
        "the barrier logs no young owner"
    );
    collect_minor(&mut heap, [owner]);
    assert!(heap.is_live(child) && !heap.is_old(child));
    assert_eq!(
        remembered_owners(&heap),
        1,
        "the promoted owner may hold a young child"
    );
    promoted_pair_is_released(&mut heap, owner, child);
}

/// Once the promoted owner and child are old, the owner is dropped at the next full
/// collection after the barrier has settled.
fn promoted_pair_is_released(heap: &mut Heap, owner: Value, child: Value) {
    collect_minor(heap, []);
    assert!(heap.is_live(owner) && heap.is_old(owner));
    assert!(heap.is_live(child) && heap.is_old(child));
    // The owner, not written since it was carried, holds nothing young and is dropped; the
    // child just promoted is carried once.
    assert!(!heap.carried_owners.contains(&owner));
    assert_eq!(remembered_owners(heap), 1);
    collect_minor(heap, []);
    assert_eq!(
        remembered_owners(heap),
        0,
        "nothing was written or promoted"
    );
    collect_minor(heap, []);
    assert!(heap.is_live(child) && remembered_owners(heap) == 0);
    heap.collect([]);
    assert!(!heap.is_live(owner) && !heap.is_live(child));
}
