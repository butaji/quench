//! Array record tests: the array record's element backing, its owners and its extras.

use super::*;

use super::super::ArrayElements;
use crate::heap::element_arena::ElementArena;
use crate::heap::extras_arena::ExtrasArena;

fn values(array: &ArrayObject, extras: &ExtrasArena, arena: &ElementArena) -> Vec<Value> {
    array.elements(extras).to_vec(arena)
}

#[test]
fn an_array_without_extras_keeps_its_backing_in_its_payload_word() {
    let mut extras = ExtrasArena::default();
    let mut arena = ElementArena::default();
    let elements = ArrayElements::from_slice(&mut arena, &[Value::integer(1), Value::integer(2)]);
    let handle = elements.retain(&mut arena);
    let mut array = ArrayObject::new(Object::new(Value::NULL), handle, &mut extras, &mut arena);
    assert!(!array.has_extras());
    assert_eq!(array.elements(&extras).run(), elements.run());
    assert_eq!(array.plain_storage_start(), None);
    assert_eq!(elements.owner_count(&arena), 2);
    let copy = array.duplicate(&mut extras, &mut arena);
    assert_eq!(elements.owner_count(&arena), 3);
    assert_eq!(values(&copy, &extras, &arena), values(&array, &extras, &arena));
    copy.release_owned(&mut extras, &mut arena);
    assert_eq!(elements.owner_count(&arena), 2);
    array.release_owned(&mut extras, &mut arena);
    assert_eq!(elements.owner_count(&arena), 1);
    // The empty backing and a fresh array own nothing.
    let empty = ArrayObject::fresh(
        Value::NULL,
        ArrayElements::new(),
        &mut extras,
        &mut arena,
    );
    assert!(empty.owns_nothing());
    assert_eq!(empty.elements(&extras).len(&arena), 0);
}

#[test]
fn extras_take_an_arrays_backing_with_them() {
    let mut extras = ExtrasArena::default();
    let mut arena = ElementArena::default();
    let elements = ArrayElements::from_slice(&mut arena, &[Value::integer(3)]);
    let handle = elements.retain(&mut arena);
    let mut array = ArrayObject::fresh(Value::NULL, handle, &mut extras, &mut arena);
    array.watch_as(&mut extras, &mut arena, Default::default());
    assert!(array.has_extras());
    assert_eq!(values(&array, &extras, &arena), [Value::integer(3)]);
    assert_eq!(elements.owner_count(&arena), 2);
    let copy = array.duplicate(&mut extras, &mut arena);
    assert!(copy.has_extras());
    assert_eq!(elements.owner_count(&arena), 3);
    array
        .elements_mut(&mut extras, &mut arena)
        .make_mut(&mut arena)
        .push(&mut arena, Value::integer(4));
    assert_eq!(
        values(&array, &extras, &arena),
        [Value::integer(3), Value::integer(4)]
    );
    assert_eq!(values(&copy, &extras, &arena), [Value::integer(3)]);
    assert_eq!(elements.owner_count(&arena), 2);
    // A new array of an object with extras takes the new backing in them.
    let fresh = ArrayElements::from_slice(&mut arena, &[Value::integer(5)]);
    let rebuilt = ArrayObject::new(Object::new(Value::NULL), fresh, &mut extras, &mut arena);
    assert_eq!(values(&rebuilt, &extras, &arena), [Value::integer(5)]);
    rebuilt.release_owned(&mut extras, &mut arena);
    copy.release_owned(&mut extras, &mut arena);
    array.release_owned(&mut extras, &mut arena);
    assert_eq!(elements.owner_count(&arena), 1);
}

#[test]
fn array_records_round_trip_through_a_snapshot_with_and_without_extras() {
    for extras_on in [false, true] {
        let mut extras = ExtrasArena::default();
        let mut arena = ElementArena::default();
        let elements =
            ArrayElements::from_slice(&mut arena, &[Value::integer(6), Value::NULL]);
        let mut array = ArrayObject::fresh(Value::NULL, elements, &mut extras, &mut arena);
        if extras_on {
            array.mark_indexed_descriptors(&mut extras, &mut arena);
        }
        let mut writer = crate::snapshot::Writer::new();
        array.write_snapshot(&mut writer, &extras).unwrap();
        let bytes = writer.finish();
        let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
        let restored = ArrayObject::read_snapshot(&mut reader).unwrap();
        assert_eq!(restored.has_extras(), extras_on);
    }
}
