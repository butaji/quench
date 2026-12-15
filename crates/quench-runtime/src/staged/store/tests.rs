use quench_edge::ShapeId;

use super::*;
use crate::Value;
use crate::heap::{Heap, Object};

/// An object of `count` int32 properties, in packed inline storage where they fit.
fn object_of(heap: &mut Heap, count: usize) -> (Value, ShapeId) {
    for shape in 1..=count as u32 {
        let shape = ShapeId::from_raw(shape);
        heap.register_property_shape(shape, shape.index(), None);
    }
    let object = heap.alloc_object(Object::new(Value::NULL));
    for shape in 1..=count as u32 {
        heap.property_add(object, Value::integer(0), ShapeId::from_raw(shape));
    }
    let shape = heap.object(object).unwrap().exact_shape();
    (object, shape)
}

fn read(heap: &Heap, object: Value, shape: ShapeId, slot: u16) -> Option<Value> {
    // SAFETY: a live record of the shape, whose slot it holds.
    unsafe {
        crate::staged::concrete_own_field_hit(
            heap.object(object).unwrap(),
            heap,
            shape,
            slot,
        )
    }
}

fn store(heap: &mut Heap, object: Value, shape: ShapeId, slot: u16, value: Value) -> bool {
    let id = object.direct_object_index().unwrap();
    // SAFETY: a live record of the shape, whose slot it holds.
    unsafe { concrete_own_store(heap, id, super::StoreGuard::Shape(shape), slot, value) }
}

#[test]
fn a_packed_store_takes_integers_references_and_constants_and_leaves_the_rest() {
    let mut heap = Heap::new();
    let (object, shape) = object_of(&mut heap, 2);
    let other = heap.alloc_object(Object::new(Value::NULL));
    for value in [
        Value::integer(-7),
        Value::integer(1 << 20),
        other,
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
        Value::FALSE,
    ] {
        assert!(store(&mut heap, object, shape, 1, value), "{value:?}");
        assert_eq!(read(&heap, object, shape, 1), Some(value));
        assert_eq!(
            read(&heap, object, shape, 0),
            Some(Value::integer(0)),
            "the other half stays"
        );
    }
}

#[test]
fn a_packed_store_refuses_what_it_cannot_hold() {
    let mut heap = Heap::new();
    let (object, shape) = object_of(&mut heap, 2);
    let before = read(&heap, object, shape, 1);
    for value in [Value::number(1.5), Value::integer(i32::MAX)] {
        assert!(
            !store(&mut heap, object, shape, 1, value),
            "{value:?} has no narrow form"
        );
        assert_eq!(
            read(&heap, object, shape, 1),
            before,
            "a refused store changes nothing"
        );
    }
    assert!(
        !store(&mut heap, object, ShapeId::from_raw(shape.raw() + 1), 1, Value::integer(1)),
        "another shape leaves"
    );
}

#[test]
fn a_flat_store_takes_any_value() {
    let mut heap = Heap::new();
    let (object, shape) = object_of(&mut heap, crate::value_vec::INLINE_PROPERTY_COUNT + 2);
    let slot = crate::value_vec::INLINE_PROPERTY_COUNT as u16 + 1;
    for value in [Value::number(1.5), Value::integer(i32::MAX), Value::NULL] {
        assert!(store(&mut heap, object, shape, slot, value), "{value:?}");
        assert_eq!(read(&heap, object, shape, slot), Some(value));
    }
}

/// The store's holes are its shape, packed half offset and flat offset, in that order,
/// whatever their values: a stencil patches them and runs one code.
#[test]
fn the_store_leaves_its_operands_as_holes_not_trace() {
    let run = |shape: ShapeId, slot: u16| {
        let mut stage = crate::staged::trace::Trace::default();
        let (record, id, value) = (stage.constant(0), stage.constant(1), stage.constant(2));
        own_store(&mut stage, record, id, super::StoreGuard::Shape(shape), slot, (value, crate::typed_ir::Type::ANY), ());
        (stage.ops, stage.holes)
    };
    let (first, holes) = run(ShapeId::from_raw(3), 1);
    let (second, other) = run(ShapeId::from_raw(40), 2);
    assert_eq!(first, second);
    assert_eq!(holes, [3, 4, 8]);
    assert_eq!(other, [40, 8, 16]);
}

/// The operations of the shared own store of a value the frame proved of type `fact`.
fn trace_of(fact: Type) -> Vec<String> {
    let mut stage = crate::staged::trace::Trace::default();
    let (record, id, value) = (stage.constant(0), stage.constant(1), stage.constant(2));
    own_store_proved(&mut stage, record, id, 1, (value, fact), ());
    stage.ops
}

fn count(ops: &[String], operation: &str) -> usize {
    ops.iter()
        .filter(|line| line.starts_with(operation))
        .count()
}

/// The binding time of the value's type decides the store's shape: an immediate type
/// folds the barrier away, an int32 takes the integer narrow arm alone, and nothing known
/// keeps the gate and the generic encoder.
#[test]
fn a_static_fact_folds_the_barrier_and_selects_the_integer_narrow_arm() {
    let (generic, int32) = (trace_of(Type::ANY), trace_of(Type::INT32));
    assert_eq!(
        count(&generic, "store_gate"),
        1,
        "an unknown value asks the gate"
    );
    for immediate in [
        Type::NUMBER,
        Type::INT32,
        Type::language(ValueType::Boolean),
        Type::NULLISH,
    ] {
        assert_eq!(
            count(&trace_of(immediate), "store_gate"),
            0,
            "{immediate:?} names no heap record"
        );
    }
    assert_eq!(
        count(&trace_of(Type::language(ValueType::Object)), "store_gate"),
        1,
        "an object needs the barrier"
    );
    assert_eq!(
        count(&generic, "choose"),
        count(&int32, "choose") + 1,
        "an int32 needs no tag test"
    );
    assert!(int32.len() < generic.len());
}

#[test]
fn a_slot_holds_test_names_the_classes_its_type_has() {
    let ops = |holds: Type| {
        let mut stage = crate::staged::trace::Trace::default();
        let bits = stage.constant(0);
        slot_holds(&mut stage, bits, holds);
        stage.ops
    };
    let never = ops(Type::language(ValueType::String));
    assert_eq!(count(&never, "any"), 0, "no class of the type is testable");
    assert_eq!(count(&ops(Type::INT32), "any"), 1);
    let nullable = Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH);
    assert_eq!(
        count(&ops(nullable), "any"),
        3,
        "an object, null and undefined"
    );
}
