//! Heap and collector tests: memory census.

use super::*;

#[cfg(feature = "profile-gc-time")]
#[test]
fn gc_time_profile_records_collection_phases_without_aggregate_counters() {
    let mut heap = Heap::new();
    let kept = heap.alloc(Cell::Error("kept".into()));
    heap.collect([kept]);

    let profile = heap.gc_profile();
    assert!(profile.mark_nanos + profile.sweep_nanos + profile.mark_clear_nanos > 0);
    assert_eq!(heap.stats().1, 1);
}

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
        shared: false,
        detached: false,
        max_byte_length: 16,
        resizable: false,
        immutable: false,
    });
    assert_eq!(heap.stats().5, 16);
    heap.collect([buffer]);
    assert_eq!(heap.stats().5, 16);
    heap.collect([]);
    assert_eq!(heap.stats().5, 0);
}

#[cfg(feature = "profile-memory")]
#[test]
fn out_of_line_object_metadata_is_included_in_live_memory_totals() {
    let mut heap = Heap::new();
    let object = heap.alloc_object(plain_object());
    let before = heap.memory_stats().3;
    // An object lives in its record family or a legacy cell; `Heap::object_mut` finds either.
    let data = heap.object_mut(object).unwrap();
    data.set_arguments_object();
    data.set_arguments_map(32);
    data.set_module_namespace();
    data.set_module_bindings(vec![(0, crate::vm::program_store::ProgramId::MAIN, 0)]);
    data.set_deferred_module(Some(crate::ModuleSource::text(
        "module.js",
        "export const value = 1;",
    )));

    assert!(heap.memory_stats().3 > before);
    assert!(heap.live_payload_bytes()[CellKind::Object as usize] > 0);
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

#[test]
#[cfg(not(feature = "profile-aggregate"))]
fn memory_census_counts_array_allocations_once_across_storage_and_collection() {
    let mut heap = Heap::new();
    let empty_direct = heap.alloc_array(ArrayObject::new(plain_object(), ArrayElements::new()));
    assert_empty_array_census(&heap);

    let source = ArrayElements::from([Value::integer(1), Value::integer(2), Value::integer(3)]);
    let source_payload_bytes = source.capacity() * size_of::<Value>();
    let header_bytes = source.allocated_bytes() - source_payload_bytes;
    let direct = heap.alloc_array(ArrayObject::new(plain_object(), source.clone()));
    assert!(direct.direct_array_index().is_some());
    assert_shared_array_census(&heap, source_payload_bytes, header_bytes);

    // A double has no narrow form, so the collection below keeps the grown backing wide.
    heap.array_elements_mut(direct)
        .unwrap()
        .make_mut()
        .push(Value::number(0.5));
    let grown = heap.array_elements(direct).unwrap();
    assert!(grown.capacity() > source.capacity());
    let grown_payload_bytes = grown.capacity() * size_of::<Value>();
    assert_eq!(
        &*source.as_slice(),
        &[Value::integer(1), Value::integer(2), Value::integer(3)]
    );
    heap.collect([empty_direct, direct]);
    let detached = heap.memory_composition();
    assert_eq!(detached.dense_array_backing_count, 1);
    assert_eq!(detached.dense_array_elements_bytes, grown_payload_bytes);
    assert_eq!(detached.dense_array_headers_bytes, header_bytes);

    heap.array_elements_mut(direct)
        .unwrap()
        .make_mut()
        .truncate(0);
    assert!(heap.array_elements(direct).unwrap().is_empty());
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
#[cfg(not(feature = "profile-aggregate"))]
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
    use crate::typed_ir::Type;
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
            let mut object = Object::with_property_storage(Value::NULL, properties, inline);
            if storage == "extras" {
                object.set_extensible(false);
            }
            let published = publish(&mut heap, object);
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
    let width = super::super::cell::SPARSE_CLONE_MIN_SLOTS;
    let slots = EnvironmentSlots::from_values(std::iter::repeat_n(Value::UNDEFINED, width));
    let (owner, _) = heap.alloc_environment(
        Value::UNDEFINED,
        0,
        slots,
        EnvironmentScopeRef::of_program(0),
    );
    let Some(crate::heap::EnvironmentRecord { slots, .. }) = heap.environment(owner) else {
        unreachable!()
    };
    let sparse = slots
        .iteration_copy(owner, &[], crate::bytecode::Resets::listed(&[]), |_, _| {
            None
        })
        .unwrap();
    assert!(sparse.dense().is_none());
    let sparse_bytes = sparse.0.allocated_bytes();
    let (copy, _) = heap.alloc_environment(owner, 0, sparse, EnvironmentScopeRef::of_program(0));
    let census = heap.memory_composition();
    assert_eq!(census.environment_logical_slots, 2 * width);
    assert_eq!(census.environment_sparse_count, 1);
    assert_eq!(
        census.environment_storage_bytes,
        (1 + super::super::cell::ENVIRONMENT_PREFIX_WORDS) * size_of::<usize>()
            + width * size_of::<EnvironmentSlot>()
            + sparse_bytes
    );
    assert!(sparse_bytes < width * size_of::<EnvironmentSlot>());
    heap.collect([copy]);
    assert_eq!(
        heap.memory_composition().environment_storage_bytes,
        census.environment_storage_bytes
    );
    heap.collect([]);
    assert_eq!(heap.memory_composition().environment_storage_bytes, 0);
}
