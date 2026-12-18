use super::*;
use quench_edge::ShapeId;
use crate::Value;
use crate::heap::{ArrayElements, Heap, Object};
use crate::vm::for_in_valid::{Valid, base};

/// A heap with a plain object of two properties and the snapshot array of its two keys.
fn listed() -> (Heap, Value, Value) {
    let mut heap = Heap::new();
    let object = heap.alloc_object(Object::new(Value::NULL));
    let first_shape = ShapeId::from_raw(1);
    let second_shape = ShapeId::from_raw(2);
    heap.register_property_shape(first_shape, 1, None);
    heap.register_property_shape(second_shape, 2, Some((first_shape, 1)));
    heap.property_add(object, Value::integer(1), first_shape);
    heap.property_add(object, Value::integer(2), second_shape);
    let snapshot = ArrayElements::from_slice(
        &mut heap.element_arena,
        &[Value::integer(10), Value::integer(20)],
    );
    let keys = heap.alloc_fresh_array(Value::NULL, snapshot);
    (heap, object, keys)
}

fn state(heap: &mut Heap, (object, keys): (Value, Value), slot: u64) -> Value {
    let elements = [
        object,
        keys,
        Value::integer(0),
        Value::from_bits(slot),
        Value::UNDEFINED,
    ];
    let backing = ArrayElements::from_slice(&mut heap.element_arena, &elements);
    heap.alloc_fresh_array(Value::NULL, backing)
}

fn step(heap: &Heap, state: Value) -> Option<Value> {
    concrete_for_in_next(heap, state, base())
}

fn cursor(heap: &Heap, state: Value) -> Value {
    let heap_elements = heap.array(state).expect("a state").elements(&heap.extras_arena);
    heap_elements
        .get(&heap.element_arena, FOR_IN_CURSOR)
        .expect("the cursor")
}

/// A state whose flag is set yields its keys in order and moves its cursor; at the end of the snapshot the row
/// leaves for the full step, which jumps.
#[test]
fn a_state_whose_flag_is_set_steps_through_its_keys() {
    let (mut heap, object, keys) = listed();
    let valid = Valid::hold(|_| true).expect("a slot");
    let state = state(&mut heap, (object, keys), valid.memo());
    assert_eq!(step(&heap, state), Some(Value::integer(10)));
    assert_eq!(cursor(&heap, state), Value::integer(1));
    assert_eq!(step(&heap, state), Some(Value::integer(20)));
    assert_eq!(step(&heap, state), None, "the snapshot is exhausted");
    assert_eq!(
        cursor(&heap, state),
        Value::integer(2),
        "a leave moves nothing"
    );
}

/// A state whose flag is cleared, or that has no memo, or whose object keeps keys outside its shape, leaves
/// before its cursor moves.
#[test]
fn a_state_whose_flag_is_clear_leaves_before_writing() {
    let (mut heap, object, keys) = listed();
    let held = Valid::hold(|_| true).expect("a slot");
    let stale = state(&mut heap, (object, keys), held.memo());
    drop(held);
    assert_eq!(step(&heap, stale), None, "the listing's write cleared the flag");
    let unmemoed = state(&mut heap, (object, keys), FOR_IN_NO_MEMO);
    assert_eq!(
        step(&heap, unmemoed),
        None,
        "the keys came from the general walk"
    );
    let prototype_held = Valid::hold(|_| true).expect("a slot");
    heap.object_mutation(object)
        .expect("an object")
        .mark_as_prototype();
    let prototype = state(&mut heap, (object, keys), prototype_held.memo());
    assert_eq!(
        step(&heap, prototype),
        None,
        "an object with extras keeps keys outside its shape"
    );
    for state in [stale, unmemoed, prototype] {
        assert_eq!(cursor(&heap, state), Value::integer(0));
    }
}

/// A slot whose owner dropped it and that a new owner reopened leaves the state that named it invalid: the
/// reopened slot's memo is a new generation.
#[test]
fn a_reused_slot_does_not_validate_a_stale_state() {
    let (mut heap, object, keys) = listed();
    let held = Valid::hold(|_| true).expect("a slot");
    let stale = state(&mut heap, (object, keys), held.memo());
    drop(held);
    let reused = Valid::hold(|_| true).expect("a slot");
    assert_eq!(step(&heap, stale), None, "the stale memo names a retired generation");
    let fresh = state(&mut heap, (object, keys), reused.memo());
    assert_eq!(step(&heap, fresh), Some(Value::integer(10)));
}
