//! The array record's run identity, staged address and ownership across storage forms.

use super::*;
use crate::heap::Heap;

fn staged_header(array: &ArrayObject, arena: &ElementArena) -> Option<u64> {
    let mut stage = crate::staged::Concrete::for_elements(arena);
    crate::staged::elements::array_header(&mut stage, array as *const ArrayObject as u64, ())
}

fn shared_array(heap: &mut Heap, elements: &ArrayElements, watched: bool) -> ArrayObject {
    let (extras, arena) = heap.arenas_mut();
    let mut array = ArrayObject::new(
        Object::new(Value::NULL),
        elements.retain(arena),
        extras,
        arena,
    );
    if watched {
        array.watch_as(extras, arena, Default::default());
    }
    array
}

#[test]
fn an_array_without_extras_keeps_its_run_in_its_payload_word() {
    let mut heap = Heap::new();
    let elements = ArrayElements::from_slice(
        heap.element_arena_mut(),
        &[Value::integer(1), Value::integer(2)],
    );
    let array = shared_array(&mut heap, &elements, false);
    assert!(!array.has_extras());
    assert_eq!({ array.object.payload }, u64::from(elements.run().raw()));
    let arena = heap.element_arena();
    let values = arena.elements(elements.run()).as_ptr() as u64;
    let header = values - crate::heap::NATIVE_ARRAY_LAYOUT.header_values_offset as u64;
    assert_eq!(staged_header(&array, arena), Some(header));
    assert_eq!(
        array.properties(heap.extras_arena()).into_parts().0 & VALUE_VEC_START_BITS,
        EMPTY_POSITION
    );
    assert_eq!(array.plain_storage_start(), None);
    assert_eq!(elements.owner_count(arena), 2);
    let copy = shared_array(&mut heap, &elements, false);
    assert_eq!(elements.owner_count(heap.element_arena()), 3);
    let first = heap.alloc_array(array);
    let second = heap.alloc_array(copy);
    assert_eq!(heap.array_values(first), heap.array_values(second));
    let object = Object::new(Value::NULL);
    assert!(!object.is_array());
    assert!(object.elements(heap.extras_arena()).is_empty(heap.element_arena()));
    assert_eq!(elements.owner_count(heap.element_arena()), 3);
    heap.collect([]);
    assert_eq!(elements.owner_count(heap.element_arena()), 1);
    let (extras, arena) = heap.arenas_mut();
    let empty = ArrayObject::fresh(Value::NULL, ArrayElements::new(), extras, arena);
    assert!(empty.owns_nothing());
    assert_eq!(empty.elements(extras).len(arena), 0);
    elements.release(arena);
}

#[test]
fn extras_take_an_arrays_backing_with_them() {
    let mut heap = Heap::new();
    let elements = ArrayElements::from_slice(heap.element_arena_mut(), &[Value::integer(3)]);
    let mut array = shared_array(&mut heap, &elements, true);
    assert!(array.has_extras() && !array.owns_nothing());
    assert_eq!(staged_header(&array, heap.element_arena()), None);
    assert_eq!(elements.owner_count(heap.element_arena()), 2);
    let copy = shared_array(&mut heap, &elements, true);
    assert!(copy.has_extras());
    let (extras, arena) = heap.arenas_mut();
    assert_eq!(elements.owner_count(arena), 3);
    array
        .elements_mut(extras, arena)
        .make_mut(arena)
        .push(arena, Value::integer(4));
    assert_eq!(
        array.elements(extras).to_vec(arena),
        [Value::integer(3), Value::integer(4)]
    );
    assert_eq!(copy.elements(extras).to_vec(arena), [Value::integer(3)]);
    assert_eq!(staged_header(&array, arena), None);
    assert_eq!(elements.owner_count(arena), 2);
    let mut object = Object::new(Value::NULL);
    object.watch_as(extras, arena, Default::default());
    let new = ArrayElements::from_slice(arena, &[Value::integer(5)]);
    let rebuilt = ArrayObject::new(object, new, extras, arena);
    assert!(rebuilt.has_extras());
    assert_eq!(rebuilt.elements(extras).to_vec(arena), [Value::integer(5)]);
    assert_eq!(elements.owner_count(arena), 2);
    for record in [array, copy, rebuilt] {
        heap.alloc_array(record);
    }
    heap.collect([]);
    assert_eq!(elements.owner_count(heap.element_arena()), 1);
    elements.release(heap.element_arena_mut());
}

#[test]
fn array_records_round_trip_through_a_snapshot_with_and_without_extras() {
    for watched in [false, true] {
        let mut extras = ExtrasArena::default();
        let mut arena = ElementArena::default();
        let elements = ArrayElements::from_slice(&mut arena, &[Value::integer(6), Value::NULL]);
        let mut array = ArrayObject::fresh(Value::NULL, elements, &mut extras, &mut arena);
        if watched {
            array.mark_indexed_descriptors(&mut extras, &mut arena);
        }
        let mut writer = crate::snapshot::Writer::new();
        array.write_snapshot(&mut writer, &extras, &arena).unwrap();
        let bytes = writer.finish();
        let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
        let restored = ArrayObject::read_snapshot(&mut reader, &mut extras, &mut arena).unwrap();
        assert_eq!(restored.has_extras(), watched);
        assert_eq!(restored.has_indexed_descriptors(&extras), watched);
        assert_eq!(
            restored.elements(&extras).to_vec(&arena),
            [Value::integer(6), Value::NULL]
        );
        assert_eq!(restored.elements(&extras).owner_count(&arena), 1);
        assert_eq!(
            restored.properties(&extras).into_parts().0 & VALUE_VEC_START_BITS,
            EMPTY_POSITION
        );
    }
}
