//! Heap and collector tests: direct array records.

use super::*;
use crate::heap::cell::EnvironmentSlotState;
use crate::heap::{EnvironmentRead, EnvironmentRun, EnvironmentRuns};

#[test]
fn direct_array_record_base_resolves_the_current_live_array_value() {
    let mut heap = Heap::new();
    assert!(heap.array_record_base().is_none());

    let array = new_array(&mut heap, &[Value::integer(7)]);
    let id = array
        .direct_array_index()
        .expect("ordinary array uses a direct record");
    let base = heap
        .array_record_base()
        .expect("direct array allocation reserves its record range");
    // SAFETY: `array` is a live direct-array Value owned by `heap`; its ID resolves within
    // the base returned by that same heap.
    let record = unsafe { &*base.add(id as usize) };
    assert!(std::ptr::eq(
        record,
        heap.array(array).expect("live array record")
    ));

    let shared_elements = {
        heap.retained_array_elements(array).expect("array elements")
    };
    let shared = heap.alloc_new_array(plain_object(), shared_elements);
    {
        heap.array_mutation(array).expect("array elements").push_element(Value::integer(9));
    }
    // Growing the elements may move the backing or keep it (the allocator decides); the
    // record range stays put and each array sees its own elements.
    assert_eq!(heap.array_record_base(), Some(base));
    assert_each_array_sees_its_own_elements(&heap, array, shared);
}

/// `array` grew to `[7, 9]` and its copy `shared` kept `[7]`: each sees its own elements.
fn assert_each_array_sees_its_own_elements(heap: &Heap, array: Value, shared: Value) {
    assert_eq!(
        heap.array(array)
            .unwrap()
            .elements(&heap.extras_arena)
            .to_vec(&heap.element_arena),
        vec![Value::integer(7), Value::integer(9)]
    );
    assert_eq!(
        heap.array(shared)
            .unwrap()
            .elements(&heap.extras_arena)
            .to_vec(&heap.element_arena),
        vec![Value::integer(7)]
    );
}

#[test]
fn far_sparse_writes_over_a_holey_dense_prefix_stay_sparse() {
    let mut heap = Heap::new();
    let mut prefix = vec![Value::DELETED; MAX_DENSE_ARRAY_HOLE_LENGTH];
    prefix[0] = Value::number(1.0);
    let array = new_array(&mut heap, &prefix);
    let index = 2 * MAX_DENSE_ARRAY_HOLE_LENGTH;
    heap.sparse_set(array, index, Value::number(2.0));
    assert_eq!(heap.sparse_length(array), Some(index + 1));
    assert_eq!(
        heap.array_elements(array)
            .map(|dense| dense.len(&heap.element_arena)),
        Some(MAX_DENSE_ARRAY_HOLE_LENGTH)
    );
    assert_eq!(heap.sparse_get(array, index), Some(Value::number(2.0)));
}

#[test]
fn sparse_array_metadata_is_removed_before_a_slot_is_reused() {
    let mut heap = Heap::new();
    let array = new_array(&mut heap, &[]);
    let slot = array.heap_index().unwrap();
    let index = MAX_DENSE_ARRAY_HOLE_LENGTH + 1;
    heap.sparse_set(array, index, Value::number(7.0));
    assert_eq!(heap.sparse_get(array, index), Some(Value::number(7.0)));

    heap.collect([]);

    let reused = new_array(&mut heap, &[]);
    assert_eq!(reused.heap_index(), Some(slot));
    assert_eq!(heap.sparse_get(reused, index), None);
    assert_eq!(heap.sparse_length(reused), None);
}

#[test]
fn direct_array_records_trace_values_and_release_shared_backing() {
    let mut heap = Heap::new();
    let object = heap.alloc_object(plain_object());
    let first_child = heap.alloc(Cell::Error("first".into()));
    let second_child = heap.alloc(Cell::Error("second".into()));
    let shared = ArrayElements::from_slice(
        &mut heap.element_arena,
        &[first_child, Value::number(1.0)],
    );
    let first_handle = shared.retain(&mut heap.element_arena);
    let first = heap.alloc_new_array(plain_object(), first_handle);
    let second_handle = shared.retain(&mut heap.element_arena);
    let second = heap.alloc_new_array(plain_object(), second_handle);
    shared.release(&mut heap.element_arena);

    assert_shared_backing_held(&heap, object, first);
    let first_root = heap.root(first);
    set_element(&mut heap, first, 1, second_child);
    assert_eq!(heap.collect([]), Vec::new());
    assert!(heap.is_live(first));
    assert!(!heap.is_live(second));
    assert!(heap.is_live(first_child));
    assert!(heap.is_live(second_child));
    let elements = heap.array_elements(first).unwrap();
    assert_eq!(elements.get(&heap.element_arena, 1), Some(second_child));
    assert_eq!(elements.owner_count(&heap.element_arena), 1);
    assert!(heap.release_root(first_root));
    heap.collect([]);
    assert!(!heap.is_live(first));
    assert!(!heap.is_live(first_child));
    assert!(!heap.is_live(second_child));
}

/// Both arrays are direct records over one shared backing, which the two of them keep alive.
fn assert_shared_backing_held(heap: &Heap, object: Value, first: Value) {
    assert!(first.direct_array_index().is_some());
    assert_eq!(object.direct_object_index(), Some(0));
    assert_eq!(first.direct_array_index(), Some(0));
    assert_ne!(object, first);
    assert!(heap.array(object).is_none());
    assert!(heap.object(object).is_some());
    assert!(heap.object(first).is_some());
    assert!(heap.get(first).is_none());
    assert_eq!(
        heap.array_elements(first)
            .unwrap()
            .owner_count(&heap.element_arena),
        2
    );
}

#[test]
fn direct_array_records_trace_and_remove_sparse_elements() {
    let mut heap = Heap::new();
    let array = new_array(&mut heap, &[]);
    let child = heap.alloc(Cell::Error("sparse child".into()));
    let index = MAX_DENSE_ARRAY_HOLE_LENGTH + 1;
    heap.sparse_set(array, index, child);
    let array_root = heap.root(array);

    heap.collect([]);
    assert!(heap.is_live(array));
    assert!(heap.is_live(child));
    assert_eq!(heap.sparse_get(array, index), Some(child));

    assert!(heap.release_root(array_root));
    heap.collect([]);
    assert!(!heap.is_live(array));
    assert!(!heap.is_live(child));
}

#[test]
fn dense_storage_reads_writes_and_native_views_share_the_owner_checks() {
    let mut heap = Heap::new();
    let run = heap
        .environment_runs
        .copy_from_values(vec![Value::UNDEFINED, Value::DELETED, Value::integer(42)].into_iter());
    let storage = heap.environment_runs.header_address(run);
    check_owned_storage_reads_and_writes(&mut heap, run, storage);
    check_owned_writes_reach_storage(&mut heap, run, storage);
    check_native_views_follow_the_owner(storage);
    check_empty_storage_rejects_access(&mut heap);
    check_shared_storage_rejects_access(&mut heap, run);
    // Scoped descriptors did not consume the owner or leave it marked/uninitialized.
    assert_eq!(heap.environment_runs.dense_plain(run, 0), Some(Value::integer(7)));
    assert_eq!(heap.environment_runs.dense_plain(run, 1), None);
    assert_eq!(heap.environment_runs.dense_plain(run, 2), Some(Value::integer(99)));
}

/// Reads and writes the owner's dense storage through its header, and the owner's own slots see the
/// same values.
fn check_owned_storage_reads_and_writes(heap: &mut Heap, run: EnvironmentRun, storage: *const usize) {
    let len = heap.environment_runs.len(run);
    // SAFETY: the owner stays live; each operation borrows only for its duration. Writes contain no
    // heap references and no guest or collection can run here.
    unsafe {
        assert_eq!(EnvironmentRuns::read_storage(storage, 0), Some(Value::UNDEFINED));
        assert_eq!(EnvironmentRuns::read_storage(storage, 1), None);
        assert_eq!(EnvironmentRuns::read_storage(storage, len as u16), None);
        assert_eq!(EnvironmentRuns::read_storage(std::ptr::null(), 0), None);
        assert_eq!(EnvironmentRuns::write_storage(storage, 0, Value::integer(7)), Some(()));
        assert_eq!(EnvironmentRuns::write_storage(storage, 1, Value::integer(7)), None);
        assert_eq!(EnvironmentRuns::write_storage(storage, len, Value::integer(7)), None);
        assert_eq!(EnvironmentRuns::write_storage(std::ptr::null(), 0, Value::integer(7)), None);
    }
}

/// The owner's own slot writes are the values its storage reads.
fn check_owned_writes_reach_storage(heap: &mut Heap, run: EnvironmentRun, storage: *const usize) {
    assert_eq!(heap.environment_runs.owned(run, 0), Some(Value::integer(7)));
    *heap.environment_runs.owned_mut(run, 2).unwrap() = Value::integer(99);
    // SAFETY: the owner stays live, and the read borrows only for its duration.
    assert_eq!(unsafe { EnvironmentRuns::read_storage(storage, 2) }, Some(Value::integer(99)));
}

/// The native views of the owner's storage are its own dense view, and none for a null pointer.
fn check_native_views_follow_the_owner(storage: *const usize) {
    // SAFETY: the owner stays live, and the views borrow only for this call.
    unsafe {
        let view = EnvironmentRuns::native_storage_view(storage);
        assert_eq!(view.map(|(_, len)| len), Some(3));
        assert_eq!(EnvironmentRuns::native_storage_view(std::ptr::null()), None);
    }
}

/// An owner with no slots has storage that rejects every access and views nothing.
fn check_empty_storage_rejects_access(heap: &mut Heap) {
    let empty = heap.environment_runs.copy_from_values(std::iter::empty());
    let empty_storage = heap.environment_runs.header_address(empty);
    // SAFETY: `empty` stays live for every operation, which borrows only for its duration.
    unsafe {
        assert_eq!(EnvironmentRuns::read_storage(empty_storage, 0), None);
        assert_eq!(EnvironmentRuns::write_storage(empty_storage, 0, Value::TRUE), None);
        assert_eq!(
            EnvironmentRuns::native_storage_view(empty_storage).map(|(_, len)| len),
            Some(0)
        );
    }
}

/// A copy of the owner that shares its slot is an environment the owner still owns: its storage
/// rejects access until the owner is read.
fn check_shared_storage_rejects_access(heap: &mut Heap, run: EnvironmentRun) {
    let owner = heap.alloc_environment(
        Value::NULL,
        1,
        run,
        EnvironmentScopeRef::of_program(0),
    )
    .0;
    let plan = heap
        .clone_environment_slots(owner, &[], crate::bytecode::Resets::listed(&[]))
        .expect("a copy");
    let shared = heap.environment_runs.commit(plan);
    let shared_storage = heap.environment_runs.header_address(shared);
    // SAFETY: `shared` and its owner stay live, and each operation borrows only for its duration.
    unsafe {
        assert_eq!(EnvironmentRuns::read_storage(shared_storage, 0), None);
        assert_eq!(EnvironmentRuns::write_storage(shared_storage, 0, Value::TRUE), None);
    }
    assert!(matches!(
        heap.environment_runs.state(shared, 0),
        Some(EnvironmentSlotState::Shared(value)) if value == owner
    ));
}
