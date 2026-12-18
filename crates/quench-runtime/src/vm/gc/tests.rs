use quench_rows::ShapeId;
use super::shape_reclaim_threshold_met;
use crate::value::Value;
use crate::vm::{
    DEFAULT_DATA_ATTRIBUTES, DEFAULT_PROPERTY_ATTRIBUTES, DictionaryTrigger, PropertyAttributes,
    Shape, ShapeAttributes, ShapeTransition, property_key::PropertyKey,
};

#[test]
fn shape_compaction_preserves_creation_metadata_without_property_slots() {
    use super::provenance;
    let (rebuilt, shape) = rebuilt_creation_metadata_chain();
    assert_eq!(
        provenance::shape_names(&rebuilt, shape),
        (Some(7), Some((Value::heap(17), false)), true)
    );
    assert!(provenance::shape_function_length_reconfigured(
        &rebuilt, shape
    ));
    assert_eq!(rebuilt[shape.index()].storage_len(), 1);
    assert_eq!(super::active_shape_attributes(&rebuilt, shape).len(), 1);
}

/// The creation metadata chain of the test: a function name, its two reconfigurations, a
/// constructed record and one data field, as (transition, storage length) pairs.
fn creation_metadata_transitions() -> [(ShapeTransition, usize); 5] {
    [
        (ShapeTransition::FunctionName { name: 7 }, 0),
        (ShapeTransition::FunctionNameReconfigured, 0),
        (ShapeTransition::FunctionLengthReconfigured, 0),
        (
            ShapeTransition::Constructed {
                constructor: Value::heap(17),
                new_target_is_base: false,
            },
            0,
        ),
        (
            ShapeTransition::Add {
                key: PropertyKey::string(9),
                slot: quench_rows::SlotIndex::from_word(0),
                attributes: crate::vm::AddAttributes::data(DEFAULT_DATA_ATTRIBUTES),
            },
            1,
        ),
    ]
}

/// The creation metadata chain appended and then rebuilt by compaction: the rebuilt table and
/// the chain's last shape.
fn rebuilt_creation_metadata_chain() -> (Vec<Shape>, ShapeId) {
    use super::shape_compaction::{append_compacted_shape, rebuild_shape};
    let mut shapes = vec![Shape::root()];
    let mut transitions = crate::vm::shape_transitions::ShapeTransitionIndex::default();
    let with_field =
        creation_metadata_transitions()
            .into_iter()
            .fold(ShapeId::from_word(0), |parent, (transition, storage_len)| {
                append_compacted_shape(
                    &mut shapes,
                    &mut transitions,
                    parent,
                    transition,
                    storage_len,
                )
            });
    let mut rebuilt = vec![Shape::root()];
    let shape = rebuild_shape(
        &shapes,
        &[],
        with_field,
        &mut rebuilt,
        &mut Vec::new(),
        &mut crate::vm::shape_transitions::ShapeTransitionIndex::default(),
    );
    (rebuilt, shape)
}

#[test]
fn shape_compaction_waits_until_reclaim_is_material() {
    assert!(!shape_reclaim_threshold_met(1_000, 25));
    assert!(!shape_reclaim_threshold_met(1_000, 200));
    assert!(!shape_reclaim_threshold_met(1_000, 499));
    assert!(shape_reclaim_threshold_met(1_000, 500));
}

#[test]
fn shape_gc_root_fact_is_inherited_from_symbol_and_accessor_transitions() {
    let (root, string_key) = root_and_string_key();
    symbol_shapes_keep_gc_roots(&root);
    let accessor_shape = |getter, setter| accessor_child(&string_key, getter, setter);
    // A lone setter lives in the shape's accessor table, which the shape roots.
    let table_accessor = accessor_shape(None, Some(Value::heap(3)));
    assert!(table_accessor.facts.may_have_gc_roots());
    assert!(table_accessor.facts.accessors());
    assert!(table_accessor.facts.accessor_pairs());
    // A lone getter lives in its object's slot, traced with the object.
    let slot_getter = accessor_shape(Some(Value::heap(2)), None);
    assert!(!slot_getter.facts.may_have_gc_roots());
    assert!(slot_getter.facts.accessors());
    assert!(!slot_getter.facts.accessor_pairs());
    // Both shared and distinct endpoints are traced through the slot.
    let slot_pair = accessor_shape(Some(Value::heap(2)), Some(Value::heap(3)));
    assert!(!slot_pair.facts.may_have_gc_roots());
    assert!(slot_pair.facts.accessors());
    assert!(slot_pair.facts.accessor_pairs());
}

/// The root shape and a string-keyed child: neither holds GC roots.
fn root_and_string_key() -> (Shape, Shape) {
    let root = Shape::root();
    assert!(!root.facts.may_have_gc_roots());
    let string_key = Shape::child(
        Some(ShapeId::from_raw(0)),
        ShapeTransition::Add {
            key: PropertyKey::string(crate::bytecode::Atom::from_raw(0)),
            slot: quench_rows::SlotIndex::from_word(0),
            attributes: crate::vm::AddAttributes::data(DEFAULT_DATA_ATTRIBUTES),
        },
        1,
        None,
        root.facts,
    );
    assert!(!string_key.facts.may_have_gc_roots());
    (root, string_key)
}

/// A child of `string_key` whose accessor is the given getter and setter (absent ones are `None`).
fn accessor_child(string_key: &Shape, getter: Option<Value>, setter: Option<Value>) -> Shape {
    let attributes = ShapeAttributes::record(
        PropertyAttributes {
            accessor: true,
            getter,
            setter,
            ..DEFAULT_PROPERTY_ATTRIBUTES
        },
        &mut Vec::new(),
    );
    Shape::child(
        Some(ShapeId::from_raw(1)),
        ShapeTransition::Descriptor {
            slot: quench_rows::SlotIndex::from_word(0),
            attributes,
        },
        1,
        Some(DictionaryTrigger::PropertyCount),
        string_key.facts,
    )
}

/// A symbol-keyed child holds GC roots, and so does its deletion.
fn symbol_shapes_keep_gc_roots(root: &Shape) {
    let symbol_key = PropertyKey::symbol(Value::heap(1));
    let symbol_shape = Shape::child(
        Some(ShapeId::from_raw(0)),
        ShapeTransition::Add {
            key: symbol_key,
            slot: quench_rows::SlotIndex::from_word(0),
            attributes: crate::vm::AddAttributes::data(DEFAULT_DATA_ATTRIBUTES),
        },
        1,
        None,
        root.facts,
    );
    assert!(symbol_shape.facts.may_have_gc_roots());
    let deleted_symbol_shape = Shape::child(
        Some(ShapeId::from_raw(1)),
        ShapeTransition::Delete {
            key: symbol_key,
            slot: quench_rows::SlotIndex::from_word(0),
        },
        1,
        None,
        symbol_shape.facts,
    );
    assert!(deleted_symbol_shape.facts.may_have_gc_roots());
}

#[test]
fn unreachable_secondary_realms_are_collected_while_live_closure_realm_survives() {
    const DROPPED_REALMS: usize = 20;
    let program = crate::Engine::specialize("globalThis.kept = null;", "secondary-realms.js")
        .unwrap();
    let mut vm = crate::vm::Vm::new(crate::test_host::TestHost::default());
    vm.execute(&program).unwrap();

    let kept_realm = vm.create_embedding_realm().unwrap();
    let kept_root = vm.root(kept_realm);
    let kept_closure = vm
        .evaluate_embedding_script_in_realm(kept_root, "(() => 42)", "kept-closure.js")
        .unwrap();
    let main_global = vm.proto.main_realm;
    let kept_atom = crate::vm::static_atoms::static_atom!("kept");
    vm.set_property(main_global, kept_atom, kept_closure).unwrap();
    vm.release_root(kept_root);

    let mut dropped_realms = Vec::with_capacity(DROPPED_REALMS);
    for index in 0..DROPPED_REALMS {
        let realm = vm.create_embedding_realm().unwrap();
        let realm_root = vm.root(realm);
        vm.evaluate_embedding_script_in_realm(
            realm_root,
            &format!("let x_{index} = {{ v: {index} }};"),
            "dropped-realm.js",
        )
        .unwrap();
        vm.release_root(realm_root);
        dropped_realms.push(realm);
    }

    vm.collect_inner(&program, true);

    assert!(vm.heap.is_live(kept_realm));
    assert!(
        vm.realm
            .intrinsics
            .promise_constructors
            .get(&kept_realm)
            .is_some()
    );
    assert!(vm.realm.intrinsics.error_intrinsics.get(&kept_realm).is_some());
    for dropped in dropped_realms {
        assert!(!vm.heap.is_live(dropped));
        assert!(
            vm.realm
                .intrinsics
                .promise_constructors
                .get(&dropped)
                .is_none()
        );
        assert!(vm.realm.intrinsics.error_intrinsics.get(&dropped).is_none());
        assert!(vm.realm.intrinsics.regexp_intrinsics.get(&dropped).is_none());
        assert!(
            vm.realm
                .intrinsics
                .iterator_prototypes
                .get(&dropped)
                .is_none()
        );
        assert!(vm.realm.intrinsics.intl.get(&dropped).is_none());
        assert!(!vm.realm.holds_inactive_global(dropped));
        assert!(!vm
            .realm
            .intrinsics
            .builtin_prototypes
            .keys()
            .any(|(realm, _)| *realm == dropped));
        assert!(!vm
            .realm
            .intrinsics
            .function_constructors
            .keys()
            .any(|(realm, _)| *realm == dropped));
        assert!(!vm
            .realm
            .intrinsics
            .arguments_objects
            .keys()
            .any(|(realm, _)| *realm == dropped));
    }
}

