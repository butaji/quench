use super::*;
use crate::Value;
use crate::heap::{Heap, Object, ProtoLink};
use crate::staged::stage::Stage;
use quench_edge::ShapeId;

#[test]
fn a_holder_read_needs_the_shape_and_the_link() {
    let mut heap = Heap::new();
    let shape = ShapeId::from_raw(1);
    heap.register_property_shape(shape, 1, None);
    let prototype = heap.alloc_object(Object::new(Value::NULL));
    let object = heap.alloc_object(Object::new(prototype));
    heap.property_add(object, Value::integer(1), shape);
    let record = heap.object(object).unwrap();
    let layout = record.hint_layout();
    let guard = u64::from(layout.raw());
    let header = crate::heap::layouts::word(layout);
    assert_eq!(
        ShapeId::from_raw(header as u32 & !crate::staged::ic::FORM_BITS),
        record.exact_shape()
    );
    assert_eq!(
        (header >> u32::BITS) as u32 & ProtoLink::of(prototype).bits(),
        ProtoLink::of(prototype).bits()
    );
    let hint = Value::integer(42);
    let read = |guard| concrete_holder_read(record, guard, hint);
    assert_eq!(read(guard), Some(hint));
    assert_eq!(read(guard + (1 << u32::BITS)), None, "another shape");
    assert_eq!(read(guard ^ 1), None, "another prototype");
}

#[test]
fn an_own_constant_read_needs_the_record_itself() {
    let mut heap = Heap::new();
    let shape = ShapeId::from_raw(1);
    heap.register_property_shape(shape, 1, None);
    let first = heap.alloc_object(Object::new(Value::NULL));
    let second = heap.alloc_object(Object::new(Value::NULL));
    heap.property_add(first, Value::integer(1), shape);
    heap.property_add(second, Value::integer(1), shape);
    let (one, other) = (heap.object(first).unwrap(), heap.object(second).unwrap());
    assert_eq!(one.hint_layout(), other.hint_layout(), "one layout");
    let expected = one as *const Object as u64;
    let value = Value::integer(42);
    let read = |record: &Object| concrete_own_constant_read(record, expected, value);
    assert_eq!(read(one), Some(value));
    assert_eq!(read(other), None, "another object of the layout");
}

/// The row's operands are holes in a fixed order: guard, value.
#[test]
fn the_holder_read_leaves_its_operands_as_holes() {
    let run = |guard, value| {
        let mut stage = crate::staged::trace::Trace::default();
        let record = stage.constant(0);
        holder_read(&mut stage, &Reached::bare(record), guard, value, ());
        (stage.ops, stage.holes)
    };
    let (first, holes) = run(3, 7);
    let (second, other) = run(4, 8);
    assert_eq!(first, second);
    assert_eq!(holes, [3, 7]);
    assert_eq!(other, [4, 8]);
}
