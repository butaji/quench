//! Staged property tests: own reads.

use super::*;

#[test]
fn an_own_plan_reads_its_slot_and_leaves_for_any_other_shape_or_a_primitive() {
    let mut heap = heap_of(2);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7), Value::integer(8)]);
    assert_eq!(
        read(&heap, own(shape, 1, 2), object),
        Some(Value::integer(8))
    );
    assert_eq!(
        read(&heap, own(ShapeId::from_word(shape.word() + 1), 1, 2), object),
        None,
        "another shape"
    );
    assert_eq!(
        read(&heap, own(shape, 1, 2), Value::integer(3)),
        None,
        "a primitive has no record"
    );
}

#[test]
fn a_polymorphic_plan_reads_through_the_arm_that_holds_the_shape() {
    const WIDE: usize = crate::value_vec::INLINE_PROPERTY_COUNT + 2;
    let mut heap = heap_of(WIDE as u32);
    let (first, first_shape) = object_of(&mut heap, &[Value::integer(10)]);
    let (second, second_shape) = object_of(&mut heap, &[Value::integer(20), Value::integer(31)]);
    let (third, _) = object_of(&mut heap, &[]);
    let (backed, backed_shape) = object_of(&mut heap, &[Value::integer(42); WIDE]);
    let arms: &'static [Arm<'static>] = Box::leak(Box::new([
        Arm {
            shapes: Box::leak(Box::new([first_shape])),
            ops: ops(vec![IcOp::LoadSlot {
                slot: 0,
                form: Form::Either,
                storage_len: 1,
                rep: crate::typed_ir::Representation::Tagged,
            }]),
            holds: None,
        },
        Arm {
            shapes: Box::leak(Box::new([second_shape, backed_shape])),
            ops: ops(vec![IcOp::LoadSlot {
                slot: 1,
                form: Form::Either,
                storage_len: 2,
                rep: crate::typed_ir::Representation::Tagged,
            }]),
            holds: None,
        },
    ]));
    let plan = FieldPlan::Arms(arms);
    assert_eq!(read(&heap, plan, first), Some(Value::integer(10)));
    assert_eq!(read(&heap, plan, second), Some(Value::integer(31)));
    assert_eq!(read(&heap, plan, backed), Some(Value::integer(42)));
    heap.property_add(first, Value::integer(12), 2);
    assert_eq!(read(&heap, plan, first), Some(Value::integer(12)));
    assert_eq!(read(&heap, plan, third), None, "no arm holds the shape");
}

#[test]
fn a_nested_chain_reads_each_link_from_the_previous_value() {
    let mut heap = heap_of(1);
    let (inner, shape) = object_of(&mut heap, &[Value::integer(5)]);
    let (middle, _) = object_of(&mut heap, &[inner]);
    let (outer, _) = object_of(&mut heap, &[middle]);
    let links: &'static [FieldPlan<'static>] = Box::leak(Box::new([
        own(shape, 0, 1),
        own(shape, 0, 1),
        own(shape, 0, 1),
    ]));
    assert_eq!(
        read(&heap, FieldPlan::Chain(links), outer),
        Some(Value::integer(5))
    );
    let (broken, _) = object_of(&mut heap, &[Value::integer(1)]);
    let (outer, _) = object_of(&mut heap, &[broken]);
    assert_eq!(
        read(&heap, FieldPlan::Chain(links), outer),
        None,
        "a link that is no object leaves"
    );
}

#[test]
fn a_guard_is_recorded_as_the_owners_proof_and_a_proven_shape_is_not_tested_again() {
    let mut heap = heap_of(2);
    let (object, shape) = object_of(&mut heap, &[Value::integer(7), Value::integer(8)]);
    let (read, proved) = read_owned_by(&heap, own(shape, 1, 2), object, None);
    assert_eq!(
        (read, proved),
        (Some(Value::integer(8)), vec![shape]),
        "a guard that holds is recorded"
    );
    let (read, proved) = read_owned_by(&heap, own(ShapeId::from_word(shape.word() + 1), 1, 2), object, None);
    assert_eq!(
        (read, proved),
        (None, vec![]),
        "a guard that fails proves nothing"
    );
    // A frame that holds the proof makes no guard: the read does not leave for a shape it was
    // told is proved, and records nothing again.
    let (read, proved) = read_owned_by(&heap, own(ShapeId::from_word(shape.word() + 1), 1, 2), object, Some(ShapeId::from_word(shape.word() + 1)));
    assert_eq!((read, proved), (Some(Value::integer(8)), vec![]));
}
