use crate::Value;
use crate::heap::{FunctionKind, FunctionRecord, Heap};
use quench_edge::ShapeId;

#[test]
fn function_shapes_name_the_shapes_of_live_function_records_only() {
    let mut heap = Heap::new();
    heap.track_slot_representations(&[(0, None), (1, None), (2, Some((ShapeId::from_raw(1), 1)))]);
    heap.alloc_object_with_properties(Value::NULL, ShapeId::from_raw(1), &[Value::integer(1)]);
    let (properties, inline) = heap.initial_object_storage(
        ShapeId::from_raw(2),
        &[Value::integer(1), Value::integer(2)],
        false,
    );
    let object = heap.object_with_storage(Value::NULL, properties, inline);
    heap.alloc_function_with_realm(
        FunctionRecord::new(
            object,
            FunctionKind::User(crate::vm::ProgramId::MAIN, 0),
            Value::NULL,
        ),
        Value::NULL,
    );
    let shapes = heap.function_shapes();
    assert!(shapes.contains(2), "the function record's shape");
    assert!(!shapes.contains(1), "an object record's shape");
}
