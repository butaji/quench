//! Heap and collector tests: environment slots.

use super::*;

#[test]
fn scope_slot_owners_survive_collection_and_release() {
    let mut heap = Heap::new();
    let kept = heap.alloc(Cell::Error("kept".into()));
    let owner = heap.alloc_environment_record(crate::heap::EnvironmentRecord {
        parent: Value::NULL,
        function: 0,
        slots: vec![Value::number(1.0), kept].into_boxed_slice().into(),
        scope: crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
            program: None,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: Vec::new().into(),
            with_objects: Box::default(),
        }),
    });
    let slots = heap
        .clone_environment_slots(owner, &[0], crate::bytecode::Resets::listed(&[]))
        .unwrap();
    let view = heap.alloc_environment_record(crate::heap::EnvironmentRecord {
        parent: Value::NULL,
        function: 0,
        slots,
        scope: crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
            program: None,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: Vec::new().into(),
            with_objects: Box::default(),
        }),
    });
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
    let environment = heap.alloc_environment_record(crate::heap::EnvironmentRecord {
        parent: Value::NULL,
        function: 0,
        slots: vec![value].into_boxed_slice().into(),
        scope: crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
            program: None,
            root_eval_scope: false,
            binding_site_pc: None,
            dynamic_bindings: Vec::new().into(),
            with_objects: Box::default(),
        }),
    });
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
    let environment = |heap: &mut Heap, slots: EnvironmentSlots| {
        heap.alloc_environment_record(crate::heap::EnvironmentRecord {
            parent: Value::NULL,
            function: 0,
            slots,
            scope: crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                program: Some(0),
                root_eval_scope: false,
                binding_site_pc: None,
                dynamic_bindings: Vec::new().into(),
                with_objects: Box::default(),
            }),
        })
    };
    let mut values = (0..width)
        .map(|slot| Value::number(slot as f64))
        .collect::<Vec<_>>();
    values[width - 1] = kept;
    let owner = environment(&mut heap, values.into());
    let first = heap
        .clone_environment_slots(owner, &[3], crate::bytecode::Resets::listed(&[5]))
        .unwrap();
    // A length and owner, then the fresh and reset slots, each with its index.
    assert_eq!((first.len(), first.0.len()), (width, 6));
    assert!(first.dense_storage().is_none());
    let first = environment(&mut heap, first);
    assert_eq!(heap.environment_slot(first, 3), Some(Value::number(3.0)));
    assert_eq!(heap.environment_slot(first, 5), Some(Value::UNDEFINED));
    assert_eq!(heap.environment_slot(first, 7), Some(Value::number(7.0)));
    assert_eq!(heap.environment_slot(first, width), None);
    // Writes reach whichever environment owns the slot.
    *heap.environment_slot_mut(first, 3).unwrap() = Value::number(30.0);
    *heap.environment_slot_mut(first, 7).unwrap() = Value::number(70.0);
    assert_eq!(heap.environment_slot(owner, 3), Some(Value::number(3.0)));
    assert_eq!(heap.environment_slot(owner, 7), Some(Value::number(70.0)));
    // A copy of a copy shares the first copy's own slots and the original's others.
    let second = heap
        .clone_environment_slots(first, &[], crate::bytecode::Resets::listed(&[]))
        .unwrap();
    assert_eq!(second.0.len(), 6);
    let second = environment(&mut heap, second);
    assert_eq!(heap.environment_slot_owner(second, 3), Some(first));
    assert_eq!(heap.environment_slot_owner(second, 7), Some(owner));
    assert_eq!(heap.environment_slot(second, 3), Some(Value::number(30.0)));
    // The copies keep the original and its values alive.
    heap.collect_with_object_roots([second], |_, _, _, _, _| {}, None, None, true);
    assert_eq!(heap.environment_slot(second, width - 1), Some(kept));
    assert!(matches!(heap.get(kept), Some(Cell::Error(_))));
    // A narrow environment's copy stays dense.
    let narrow = environment(&mut heap, vec![Value::TRUE; 2].into());
    assert_eq!(
        heap.clone_environment_slots(narrow, &[0], crate::bytecode::Resets::listed(&[]))
            .unwrap()
            .0
            .len(),
        2
    );
}

#[test]
fn slot_type_admission_reads_live_storage_and_rebuilds_after_remapping() {
    use crate::typed_ir::Type;
    let mut heap = Heap::new();
    let layouts = [(0, None), (1, None), (2, Some((1, 1)))];
    heap.register_shape_layouts(&layouts);
    let link = heap.alloc_object(plain_object());
    let packed = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::NULL]);
    let arena = heap.alloc_object_with_properties(Value::NULL, 2, &[link, Value::number(0.5)]);
    let extras = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::UNDEFINED]);
    heap.object_record_mut(extras)
        .unwrap()
        .set_extensible(false);
    let deleted = heap.alloc_object_with_properties(Value::NULL, 1, &[Value::DELETED]);
    assert!(heap.object(packed).unwrap().inline_properties().is_some());
    assert!(heap.object(arena).unwrap().inline_properties().is_none());
    heap.track_slot_representations(&layouts);
    let nullable = Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH);
    assert_eq!(heap.slot_type(1, 0), nullable);
    assert_eq!(heap.slot_type(2, 0), nullable);
    assert_eq!(heap.slot_type(2, 1), Type::NUMBER);
    assert_eq!(heap.unrepresented_slots(), 0);

    // A fresh admission reflects live contents, not stale observation history.
    for object in [packed, arena, extras, deleted] {
        heap.property_set(object, 0, link);
    }
    heap.track_slot_representations(&layouts);
    assert_eq!(heap.slot_type(1, 0), Type::DIRECT_OBJECT_FAMILY);
    // Reassign shape identities and re-establish the parent-owned slot projection.
    let remapped = [(0, None), (0, None), (1, None), (2, Some((2, 1)))];
    heap.remap_live_object_shapes(&[0, 2, 3], &remapped);
    assert_eq!(heap.slot_type(2, 0), Type::DIRECT_OBJECT_FAMILY);
    assert_eq!(heap.slot_type(3, 0), Type::DIRECT_OBJECT_FAMILY);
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
    heap.object_store_mut(object, object).unwrap();
    unsafe {
        pointer.write(child);
    }
    assert_eq!(heap.unrepresented_slots(), 0);
}
