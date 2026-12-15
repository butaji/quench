//! Heap and collector tests: memory census.

use super::*;
use crate::heap::BufferState;
use crate::heap::EnvironmentRead;
use crate::heap::mutation::Integrity;

#[test]
fn ordinary_object_payloads_live_in_compact_records() {
    // The header words live once per layout (`heap::layouts`), so a record is its layout id
    // plus one payload word of narrow inline values.
    assert_eq!(size_of::<Object>(), size_of::<u32>() + size_of::<u64>());
    assert_eq!(size_of::<Slot>(), size_of::<Option<Cell>>());
}

#[test]
fn array_buffer_backing_is_accounted_until_owner_collection() {
    let mut heap = Heap::new();
    let buffer = heap.alloc(Cell::ArrayBuffer {
        object: Box::new(plain_object()),
        bytes: vec![0; 16].into(),
        state: BufferState::Fixed,
    });
    assert_eq!(heap.stats().5, 16);
    heap.collect([buffer]);
    assert_eq!(heap.stats().5, 16);
    heap.collect([]);
    assert_eq!(heap.stats().5, 0);
}

/// The census of a heap whose only array holds no elements.
fn assert_empty_array_census(heap: &Heap) {
    let empty = heap.memory_composition();
    assert_eq!(empty.dense_array_backing_count, 0);
    assert_eq!(empty.dense_array_elements_bytes, 0);
    assert_eq!(empty.dense_array_headers_bytes, 0);
}

/// The census of one array whose backing is still shared with its source elements.
fn assert_shared_array_census(heap: &Heap, payload_bytes: usize, header_bytes: usize) {
    let shared = heap.memory_composition();
    assert_eq!(shared.dense_array_backing_count, 1);
    assert_eq!(shared.dense_array_elements_bytes, payload_bytes);
    assert_eq!(shared.dense_array_headers_bytes, header_bytes);
}

/// Grows a direct array that shares `source`'s backing with a double, which the backing keeps wide,
/// and returns the payload bytes of the grown backing; `source` keeps its own elements.
fn grow_shared_array(heap: &mut Heap, direct: Value, source: &ArrayElements) -> usize {
    {
        heap.array_mutation(direct).unwrap().push_element(Value::number(0.5));
    }
    let grown = heap.array_elements(direct).unwrap();
    let grown_capacity = grown.capacity(&heap.element_arena);
    assert!(grown_capacity > source.capacity(&heap.element_arena));
    assert_eq!(
        source.to_vec(&heap.element_arena),
        vec![Value::integer(1), Value::integer(2), Value::integer(3)]
    );
    grown_capacity * size_of::<Value>()
}

#[test]
fn memory_census_counts_array_allocations_once_across_storage_and_collection() {
    let mut heap = Heap::new();
    let empty_direct = heap.alloc_new_array(plain_object(), ArrayElements::new());
    assert_empty_array_census(&heap);

    let source = ArrayElements::from_slice(
        &mut heap.element_arena,
        &[Value::integer(1), Value::integer(2), Value::integer(3)],
    );
    let source_payload_bytes = source.capacity(&heap.element_arena) * size_of::<Value>();
    let header_bytes = source.allocated_bytes(&heap.element_arena) - source_payload_bytes;
    let shared = source.retain(&mut heap.element_arena);
    let direct = heap.alloc_new_array(plain_object(), shared);
    assert!(direct.direct_array_index().is_some());
    assert_shared_array_census(&heap, source_payload_bytes, header_bytes);

    // A double has no narrow form, so the collection below keeps the grown backing wide.
    let grown_payload_bytes = grow_shared_array(&mut heap, direct, &source);
    heap.collect([empty_direct, direct]);
    let detached = heap.memory_composition();
    assert_eq!(detached.dense_array_backing_count, 1);
    assert_eq!(detached.dense_array_elements_bytes, grown_payload_bytes);
    assert_eq!(detached.dense_array_headers_bytes, header_bytes);

    {
        heap.array_mutation(direct).unwrap().truncate_elements(0);
    }
    assert!(heap.array_elements(direct).unwrap().is_empty(&heap.element_arena));
    assert_census_after_release(&mut heap, grown_payload_bytes, header_bytes);
}

/// The census of a dense array's emptied backing, kept and then collected.
fn assert_census_after_release(heap: &mut Heap, grown_payload_bytes: usize, header_bytes: usize) {
    let reserved_empty = heap.memory_composition();
    assert_eq!(reserved_empty.dense_array_backing_count, 1);
    assert_eq!(
        reserved_empty.dense_array_elements_bytes,
        grown_payload_bytes
    );
    assert_eq!(reserved_empty.dense_array_headers_bytes, header_bytes);

    heap.collect([]);
    let collected = heap.memory_composition();
    assert_eq!(collected.dense_array_backing_count, 0);
    assert_eq!(collected.dense_array_elements_bytes, 0);
    assert_eq!(collected.dense_array_headers_bytes, 0);
}

#[test]
fn memory_census_accounts_for_direct_and_legacy_vectors_across_collection() {
    let mut heap = Heap::new();
    let before = heap.memory_composition();
    let direct = heap.alloc_v128([0x5a; crate::wasm::V128_BYTES]);
    assert!(direct.direct_v128_index().is_some());
    let legacy = heap.alloc_in_slot(Cell::WasmV128([0x66; crate::wasm::V128_BYTES]), false);
    assert!(legacy.direct_v128_index().is_none());
    let census = heap.memory_composition();
    assert_eq!(census.cell_counts[CellKind::WasmV128 as usize], 2);
    assert_eq!(census.direct_records, before.direct_records + 1);
    assert_eq!(census.occupied_slots, before.occupied_slots + 2);
    assert_eq!(census.v128_record_used_bytes, crate::wasm::V128_BYTES);
    assert!(census.v128_record_reserved_bytes >= census.v128_record_used_bytes);
    assert_eq!(
        census.used_bytes() - before.used_bytes(),
        crate::wasm::V128_BYTES + census.slot_size_bytes
    );
    assert_eq!(
        census.cell_counts.iter().sum::<usize>(),
        census.occupied_slots
    );
    let variant = census
        .cell_variant_names
        .iter()
        .position(|name| *name == "wasm_v128")
        .unwrap();
    assert_eq!(census.cell_variant_counts[variant], 2);
    heap.collect([direct]);
    let rooted = heap.memory_composition();
    assert_eq!(rooted.cell_counts[CellKind::WasmV128 as usize], 1);
    assert_eq!(rooted.v128_record_used_bytes, crate::wasm::V128_BYTES);
    assert_eq!(heap.v128(direct), Some([0x5a; crate::wasm::V128_BYTES]));
    heap.collect([]);
    let empty = heap.memory_composition();
    assert_eq!(empty.cell_counts[CellKind::WasmV128 as usize], 0);
    assert_eq!(empty.v128_record_used_bytes, 0);
}

#[test]
fn object_publication_admits_preinitialized_slots_after_census() {
    use crate::typed_ir::{Type, TypeOfValue};
    let publishers: [(&str, fn(&mut Heap, Object) -> Value); 1] = [("object", Heap::alloc_object)];
    for (publisher, publish) in publishers {
        for storage in ["inline", "arena", "extras"] {
            let mut heap = Heap::new();
            heap.track_slot_representations(&[(0, None), (1, None)]);
            assert_eq!(heap.slot_type(1, 0), Type::NEVER);
            let value = if storage == "arena" {
                Value::number(0.5)
            } else {
                Value::NULL
            };
            let (properties, inline) = heap.initial_object_storage(1, &[value], storage != "arena");
            let object = heap.object_with_storage(Value::NULL, properties, inline);
            let published = publish(&mut heap, object);
            if storage == "extras" {
                heap.object_mutation(published)
                    .unwrap()
                    .set_integrity(Integrity::Extensible(false));
            }
            assert!(published.direct_object_index().is_some());
            assert_eq!(
                heap.slot_type(1, 0),
                Type::immediate(value),
                "{publisher}/{storage}"
            );
            assert_eq!(heap.unrepresented_slots(), 0, "{publisher}/{storage}");
            assert_eq!(
                heap.property_get(heap.object(published).unwrap(), 0),
                Some(value)
            );
        }
    }
}

#[test]
fn memory_census_distinguishes_sparse_environment_storage_from_logical_slots() {
    let mut heap = Heap::new();
    let width = crate::heap::SPARSE_CLONE_MIN_SLOTS;
    let slots = heap
        .environment_runs
        .copy_from_values(std::iter::repeat_n(Value::UNDEFINED, width));
    let (owner, _) = heap.alloc_environment(
        Value::UNDEFINED,
        0,
        slots,
        EnvironmentScopeRef::of_program(0),
    );
    let owner_bytes = heap.environment_runs.allocated_bytes(slots);
    let plan = heap
        .clone_environment_slots(owner, &[], crate::bytecode::Resets::listed(&[]))
        .unwrap();
    let sparse = heap.environment_runs.commit(plan);
    assert!(!heap.environment_runs.is_dense(sparse));
    let sparse_bytes = heap.environment_runs.allocated_bytes(sparse);
    let (copy, _) = heap.alloc_environment(owner, 0, sparse, EnvironmentScopeRef::of_program(0));
    let census = heap.memory_composition();
    assert_eq!(census.environment_logical_slots, 2 * width);
    assert_eq!(census.environment_sparse_count, 1);
    assert_eq!(
        census.environment_storage_bytes,
        owner_bytes + sparse_bytes
    );
    assert!(sparse_bytes < owner_bytes);
    heap.collect([copy]);
    assert_eq!(
        heap.memory_composition().environment_storage_bytes,
        census.environment_storage_bytes
    );
    heap.collect([]);
    assert_eq!(heap.memory_composition().environment_storage_bytes, 0);
}
