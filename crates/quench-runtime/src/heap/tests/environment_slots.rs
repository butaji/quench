//! Heap and collector tests: environment slots.

use quench_rows::Lattice;
use super::*;
use crate::heap::mutation::Integrity;
use quench_edge::ShapeId;
use crate::heap::{EnvironmentRead, EnvironmentRun};

/// An owned run of `values` in the heap's environment arena.
fn run_of(heap: &mut Heap, values: Vec<Value>) -> EnvironmentRun {
    heap.environment_runs.copy_from_values(values.into_iter())
}

/// The environment record of `run`, in a shared scope of program zero.
fn environment_of(heap: &mut Heap, run: EnvironmentRun) -> Value {
    heap.alloc_environment_record(crate::heap::EnvironmentRecord {
        parent: Value::NULL,
        function: 0,
        slots: run,
        scope: crate::heap::EnvironmentScopeRef::of_program(0),
    })
}

/// An environment record over the owned values `values`.
fn environment(heap: &mut Heap, values: Vec<Value>) -> Value {
    let run = run_of(heap, values);
    environment_of(heap, run)
}

/// A per-iteration copy of `environment`'s run (`clone_environment_slots`), committed to the arena.
fn copy_run(
    heap: &mut Heap,
    environment: Value,
    fresh: &[u16],
    reset: crate::bytecode::Resets<'_>,
) -> EnvironmentRun {
    let plan = heap
        .clone_environment_slots(environment, fresh, reset)
        .expect("a copy");
    heap.environment_runs.commit(plan)
}

#[test]
fn scope_slot_owners_survive_collection_and_release() {
    let mut heap = Heap::new();
    let kept = heap.alloc(Cell::Error("kept".into()));
    let run = run_of(&mut heap, vec![Value::number(1.0), kept]);
    let owner = environment_of(&mut heap, run);
    let slots = copy_run(&mut heap, owner, &[0], crate::bytecode::Resets::listed(&[]));
    let view = environment_of(&mut heap, slots);
    *heap.environment_slot_mut(view, 0).unwrap() = Value::number(2.0);
    let reference = heap.alloc(Cell::BindingReference {
        environment: view,
        slot: 1,
        kind: crate::bytecode::LexicalBindingKind::Mutable,
    });
    assert_eq!(heap.environment_slot(owner, 0), Some(Value::number(1.0)));
    assert_eq!(heap.environment_slot_owner(view, 1), Some(owner));
    heap.collect([reference]);
    assert_eq!(heap.environment_slot(view, 1), Some(kept));
    assert!(heap.is_live(kept));
    *heap.environment_slot_mut(view, 1).unwrap() = Value::FALSE;
    assert_eq!(heap.environment_slot(owner, 1), Some(Value::FALSE));
    heap.collect([reference]);
    assert!(!heap.is_live(kept));
    heap.collect([]);
    assert!(!heap.is_live(owner));
    assert!(!heap.is_live(view));
    assert!(!heap.is_live(reference));
}

#[test]
fn resolved_binding_reference_keeps_its_slot_owner_alive() {
    let mut heap = Heap::new();
    let value = heap.alloc(Cell::Error("kept".into()));
    let environment = environment(&mut heap, vec![value]);
    let reference = heap.alloc(Cell::BindingReference {
        environment,
        slot: 0,
        kind: crate::bytecode::LexicalBindingKind::Mutable,
    });
    heap.collect([reference]);
    assert!(heap.is_live(environment));
    assert!(heap.is_live(value));
    heap.collect([]);
    assert!(!heap.is_live(reference));
    assert!(!heap.is_live(environment));
    assert!(!heap.is_live(value));
}

#[test]
fn wide_environment_clones_store_only_the_slots_they_do_not_share() {
    let mut heap = Heap::new();
    let width = crate::heap::SPARSE_CLONE_MIN_SLOTS + 8;
    let kept = heap.alloc(Cell::Error("kept".into()));
    let mut values = (0..width)
        .map(|slot| Value::number(slot as f64))
        .collect::<Vec<_>>();
    values[width - 1] = kept;
    let owner = environment(&mut heap, values);
    let first = copy_run(&mut heap, owner, &[3], crate::bytecode::Resets::listed(&[5]));
    // A length and owner, then the fresh and reset slots, each with its index.
    assert_eq!(heap.environment_runs.len(first), width);
    assert_eq!(heap.environment_runs.body(first).len(), 6);
    assert!(!heap.environment_runs.is_dense(first));
    let first = environment_of(&mut heap, first);
    assert_eq!(heap.environment_slot(first, 3), Some(Value::number(3.0)));
    assert_eq!(heap.environment_slot(first, 5), Some(Value::UNDEFINED));
    assert_eq!(heap.environment_slot(first, 7), Some(Value::number(7.0)));
    assert_eq!(heap.environment_slot(first, width), None);
    // Writes reach whichever environment owns the slot.
    *heap.environment_slot_mut(first, 3).unwrap() = Value::number(30.0);
    *heap.environment_slot_mut(first, 7).unwrap() = Value::number(70.0);
    assert_eq!(heap.environment_slot(owner, 3), Some(Value::number(3.0)));
    assert_eq!(heap.environment_slot(owner, 7), Some(Value::number(70.0)));
    let second = copy_of_copy_shares_slots(&mut heap, owner, first);
    // The copies keep the original and its values alive.
    heap.collect_with_object_roots([second], |_, _, _, _, _| {}, None, None, true);
    assert_eq!(heap.environment_slot(second, width - 1), Some(kept));
    assert!(matches!(heap.get(kept), Some(Cell::Error(_))));
    narrow_copy_stays_dense(&mut heap);
}

/// A copy of `first`, which copied `owner`, shares `first`'s own slots and `owner`'s others.
fn copy_of_copy_shares_slots(heap: &mut Heap, owner: Value, first: Value) -> Value {
    let second = copy_run(heap, first, &[], crate::bytecode::Resets::listed(&[]));
    assert_eq!(heap.environment_runs.body(second).len(), 6);
    let second = environment_of(heap, second);
    assert_eq!(heap.environment_slot_owner(second, 3), Some(first));
    assert_eq!(heap.environment_slot_owner(second, 7), Some(owner));
    assert_eq!(heap.environment_slot(second, 3), Some(Value::number(30.0)));
    second
}

/// A narrow environment's copy stays dense.
fn narrow_copy_stays_dense(heap: &mut Heap) {
    let narrow = environment(heap, vec![Value::TRUE; 2]);
    let run = copy_run(heap, narrow, &[0], crate::bytecode::Resets::listed(&[]));
    assert_eq!(heap.environment_runs.body(run).len(), 2);
}

#[test]
fn slot_type_admission_reads_live_storage_and_rebuilds_after_remapping() {
    use crate::typed_ir::Type;
    let mut heap = Heap::new();
    let layouts = [(0, None), (1, None), (2, Some((1, 1))), (0, None)];
    heap.register_shape_layouts(&layouts);
    let link = heap.alloc_object_with_properties(Value::NULL, 3, &[]);
    let packed = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::NULL]);
    let arena = heap.alloc_object_with_properties(Value::NULL, 2, &[link, Value::number(0.5)]);
    let extras = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::UNDEFINED]);
    heap.object_mutation(extras)
        .unwrap()
        .set_integrity(Integrity::Extensible(false));
    let deleted = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::DELETED]);
    assert!(heap.object(packed).unwrap().inline_properties(&heap.extras_arena).is_some());
    assert!(heap.object(arena).unwrap().inline_properties(&heap.extras_arena).is_none());
    heap.track_slot_representations(&layouts);
    assert_admitted_live_slots(&heap);

    // A fresh admission reflects live contents, not stale observation history.
    for object in [packed, arena, extras, deleted] {
        heap.property_set(object, 0, link);
    }
    heap.track_slot_representations(&layouts);
    assert_eq!(heap.slot_type(1, 0), Type::direct_object(ShapeId::from_raw(3)));
    rebuild_after_remapping(&mut heap);
}

/// The slot types the first admission of the live contents reads: the nullable object links and the number.
fn assert_admitted_live_slots(heap: &Heap) {
    use crate::typed_ir::Type;
    let nullable = Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH);
    assert_eq!(heap.slot_type(1, 0), nullable);
    assert_eq!(heap.slot_type(2, 0), nullable);
    assert_eq!(heap.slot_type(2, 1), Type::NUMBER);
    assert_eq!(heap.unrepresented_slots(), 0);
}

/// Remapping the shapes renumbers a referent along with the parent and child sharing its slot; the
/// slot types rebuild under the new numbering.
fn rebuild_after_remapping(heap: &mut Heap) {
    use crate::typed_ir::Type;
    let remapped = [(0, None), (0, None), (1, None), (2, Some((2, 1)))];
    heap.remap_live_object_shapes(&[0, 2, 3, 1], &remapped);
    assert_eq!(heap.slot_type(2, 0), Type::direct_object(ShapeId::from_raw(1)));
    assert_eq!(heap.slot_type(3, 0), Type::direct_object(ShapeId::from_raw(1)));
    assert_eq!(heap.slot_type(3, 1), Type::NUMBER);
    assert_eq!(heap.unrepresented_slots(), 0);
}

#[test]
fn raw_slot_admission_records_write_domain_before_exposing_storage() {
    use crate::typed_ir::Type;
    let mut heap = Heap::new();
    let layouts = [(0, None), (1, None), (3, None)];
    heap.register_shape_layouts(&layouts);
    let packed = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::integer(1)]);
    let object = heap.alloc_object_with_properties(
        Value::NULL,
        2,
        &[Value::NULL, Value::integer(1), Value::integer(2)],
    );
    let child = heap.alloc_object(plain_object());
    heap.track_slot_representations(&layouts);
    // Declined storage does not admit a write capability.
    assert!(unsafe { heap.flat_property_mut_ptr_unchecked(packed, 0, Type::ANY) }.is_none());
    assert_eq!(heap.slot_type(1, 0), Type::INT32);
    let pointer = unsafe { heap.flat_property_mut_ptr_unchecked(object, 0, Type::ANY) }.unwrap();
    assert_eq!(heap.slot_type(2, 0), Type::ANY);
    // A reference-capable region logs its owner before its no-GC raw writes.
    heap.log_self_store(object).unwrap();
    unsafe {
        pointer.write(child);
    }
    assert_eq!(heap.unrepresented_slots(), 0);
}
