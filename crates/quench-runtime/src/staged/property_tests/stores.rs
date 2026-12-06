//! Staged property tests: stores.

use super::*;

#[test]
fn a_store_plan_chooses_the_adding_or_the_vm_store_and_stores_the_value_it_was_given() {
    let (add, host) = (StorePlan::Add, StorePlan::Host);
    for (plan, name) in [(add, "field_add"), (host, "field_store_host")] {
        let plans = Plans {
            read: FieldPlan::Host { atom: 0, site: 0 },
            store: plan,
        };
        let value = Value::integer(4).to_bits();
        let mut frame = Host::new(0, &plans, vec![0, Value::integer(1).to_bits(), value]);
        let mut stage = Concrete::new(std::ptr::null());
        let stored = step(
            &mut stage,
            &mut frame,
            Operation::SetField {
                value: 2,
                base: Some(1),
                atom: 7,
                site: 3,
                strict: false,
            },
        );
        assert!(matches!(stored, Step::Value(word) if word == value));
        assert_eq!(frame.log, [name]);
    }
}

#[test]
fn an_arm_is_the_slots_type_or_the_test_of_the_type_that_keeps_its_representation() {
    let arm = |slot_ty, fact| StoreArm::of((5, 2), slot_ty, fact);
    let plain = |holds| {
        Some(StoreArm {
            shape: 5,
            slot: 2,
            holds,
            raw_double: false,
            unformed: false,
            layout: false,
        })
    };
    assert_eq!(
        arm(Type::NUMBER, Type::INT32),
        plain(None),
        "the slot holds the value's type"
    );
    assert_eq!(
        arm(Type::INT32, Type::NUMBER),
        plain(Some(Type::INT32)),
        "a Number may widen an int32 slot: test the int32"
    );
    let objects = Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH);
    assert_eq!(
        arm(objects, Type::ANY),
        plain(Some(objects)),
        "an object slot admits objects and its nullish"
    );
    assert_eq!(
        arm(Type::language(ValueType::String), Type::INT32),
        None,
        "no value stores in place without widening"
    );
    assert_eq!(StorePlan::of(&[], StoreJoin::Add), StorePlan::Add);
    assert_eq!(StorePlan::of(&[], StoreJoin::Host), StorePlan::Host);
}

#[test]
fn a_widening_arm_stores_the_values_its_type_admits_in_place_and_leaves_the_rest_to_the_vm() {
    let mut heap = heap_of(1);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7)]);
    let arms: &'static [StoreArm] = Box::leak(Box::new([StoreArm {
        shape,
        slot: 0,
        holds: Some(Type::INT32),
        raw_double: false,
        unformed: false,
        layout: false,
    }]));
    let plan = StorePlan::of(arms, StoreJoin::Host);
    let (word, log) = store(&mut heap, plan, object, Value::integer(9));
    assert_eq!((word, log), (Some(Value::integer(9)), Vec::new()));
    assert_eq!(
        read(&heap, own(shape, 0, 1), object),
        Some(Value::integer(9))
    );
    let (word, log) = store(&mut heap, plan, object, Value::number(1.5));
    assert_eq!(
        (word, log),
        (Some(Value::number(1.5)), vec!["field_store_host"]),
        "the VM joins the slot's type"
    );
    assert_eq!(
        read(&heap, own(shape, 0, 1), object),
        Some(Value::integer(9)),
        "the arm changed nothing"
    );
}

/// An arm that stores `slot` of `shape` in place, with no type test and no layout to prove.
fn plain_arm(shape: u32, slot: u16) -> StoreArm {
    StoreArm {
        shape,
        slot,
        holds: None,
        raw_double: false,
        unformed: false,
        layout: false,
    }
}

#[test]
fn several_arms_store_through_the_one_that_holds_the_receivers_shape() {
    let mut heap = heap_of(2);
    let (first, first_shape) = object_of(&mut heap, &[Value::integer(1)]);
    let (second, second_shape) = object_of(&mut heap, &[Value::integer(2), Value::integer(3)]);
    let (third, _) = object_of(&mut heap, &[]);
    let arms: &'static [StoreArm] = Box::leak(Box::new([
        plain_arm(first_shape, 0),
        plain_arm(second_shape, 1),
    ]));
    let plan = StorePlan::of(arms, StoreJoin::Host);
    assert_eq!(
        store(&mut heap, plan, first, Value::integer(10)).1,
        Vec::<&str>::new()
    );
    assert_eq!(
        read(&heap, own(first_shape, 0, 1), first),
        Some(Value::integer(10))
    );
    assert_eq!(
        store(&mut heap, plan, second, Value::integer(11)).1,
        Vec::<&str>::new()
    );
    assert_eq!(
        read(&heap, own(second_shape, 1, 2), second),
        Some(Value::integer(11))
    );
    assert_eq!(
        read(&heap, own(second_shape, 0, 2), second),
        Some(Value::integer(2)),
        "the other slot stays"
    );
    unnamed_shape_stores_through_the_join(&mut heap, third, arms, plan);
}

/// A shape no arm names stores through the plan's join, and an adding join stores by adding.
fn unnamed_shape_stores_through_the_join(
    heap: &mut Heap,
    object: Value,
    arms: &'static [StoreArm],
    plan: StorePlan<'static>,
) {
    assert_eq!(
        store(heap, plan, object, Value::integer(12)).1,
        ["field_store_host"],
        "a shape no arm names"
    );
    let adding = StorePlan::of(arms, StoreJoin::Add);
    assert_eq!(
        store(heap, adding, object, Value::integer(12)).1,
        ["field_add"],
        "the join the plan names"
    );
}

#[test]
fn a_word_no_register_names_stores_through_the_sites_plan_with_the_fact_it_is_given() {
    let mut heap = heap_of(1);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7)]);
    let arms: &'static [StoreArm] = Box::leak(Box::new([StoreArm {
        shape,
        slot: 0,
        holds: None,
        raw_double: false,
        unformed: false,
        layout: false,
    }]));
    let plan = StorePlan::of(arms, StoreJoin::Host);
    let word = Value::integer(5);
    let operation = Operation::StoreField {
        base: Some(1),
        value: word.to_bits(),
        fact: Type::INT32,
        atom: 7,
        site: 3,
    };
    let (stored, log) = store_step(&mut heap, plan, vec![0, object.to_bits()], operation);
    assert_eq!((stored, log), (Some(word), Vec::new()));
    assert_eq!(read(&heap, own(shape, 0, 1), object), Some(word));
    let (_, log) = store_step(
        &mut heap,
        StorePlan::Host,
        vec![0, object.to_bits()],
        operation,
    );
    assert_eq!(log, ["field_store_host"]);
}

#[test]
fn a_layout_plan_stores_in_place_under_its_layout_id_and_leaves_any_other_receiver_to_its_join() {
    let mut heap = heap_of(2);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7)]);
    let (other, _) = object_of(&mut heap, &[Value::integer(1), Value::integer(2)]);
    let id = heap
        .record_object_value(object)
        .expect("record")
        .hint_shape();
    let plan = StorePlan::Layout {
        id,
        slot: 0,
        join: StoreJoin::Host,
    };
    assert_eq!(
        store(&mut heap, plan, object, Value::integer(9)),
        (Some(Value::integer(9)), Vec::new())
    );
    assert_eq!(
        read(&heap, own(shape, 0, 1), object),
        Some(Value::integer(9))
    );
    assert_eq!(
        store(&mut heap, plan, other, Value::integer(3)).1,
        ["field_store_host"],
        "another layout"
    );
    assert_eq!(
        read(&heap, own(shape, 0, 1), object),
        Some(Value::integer(9))
    );
}

/// Under reference counts every store into a record the last collection left marked logs, an
/// immediate overwrite too (it deletes an edge): the gate and the typed store's immediate skip
/// (`slot_store::gate_open`) both refuse it, while without counts an immediate store passes both
/// unlogged.
#[test]
fn an_immediate_store_into_a_marked_record_logs_under_counts_and_passes_without() {
    for counts in [false, true] {
        let mut heap = heap_of(2);
        let held = heap.alloc_object(Object::new(Value::NULL));
        let (object, _) = object_of(&mut heap, &[held, Value::integer(1)]);
        if counts {
            heap.set_rc(true);
        }
        heap.collect([object]);
        let record_id = object.to_bits() as u32;
        let number = Value::integer(5).to_bits();
        let watch = heap.store_watch_word() as u64;
        assert_eq!(
            watch & crate::staged::layout_offsets::STORE_WATCH_COUNTS != 0,
            counts,
            "the gate word names counts"
        );
        let mut stage = Concrete::storing(&heap);
        assert_eq!(stage.immediate_store_open(), !counts, "counts: {counts}");
        assert_eq!(
            stage.store_gate(StagedRecordSpace::Object, u64::from(record_id), number),
            !counts,
            "counts: {counts}"
        );
        let open =
            super::slot_store::gate_open(&mut stage, record_id as u64, (number, Type::INT32), ());
        assert_eq!(
            open.is_some(),
            !counts,
            "a proved-immediate store skips the gate only without counts"
        );
    }
}

#[test]
fn a_store_plan_derives_which_words_its_arms_store_once() {
    let raw = StoreArm {
        raw_double: true,
        ..plain_arm(1, 0)
    };
    let mixed: &'static [StoreArm] = Box::leak(Box::new([raw, plain_arm(2, 1)]));
    assert_eq!(
        StorePlan::of(mixed, StoreJoin::Host),
        StorePlan::Own {
            arms: mixed,
            join: StoreJoin::Host,
            raw_double: true,
            tagged: true,
        }
    );
    let only_raw: &'static [StoreArm] = Box::leak(Box::new([raw]));
    assert_eq!(
        StorePlan::of(only_raw, StoreJoin::Add),
        StorePlan::Own {
            arms: only_raw,
            join: StoreJoin::Add,
            raw_double: true,
            tagged: false,
        }
    );
}
