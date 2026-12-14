//! Payload-word tests of the object record.

use super::{ElementArena, Object};
use crate::heap::extras_arena::ExtrasArena;
use crate::value::Value;
use crate::value_vec::{INLINE_PROPERTY_COUNT, ValueArena, ValueVec};

#[test]
fn out_of_line_extras_preserve_inline_values_and_clone_state() {
    let inline: [Value; INLINE_PROPERTY_COUNT] =
        std::array::from_fn(|slot| Value::integer(11 + 2 * slot as i32));
    let mut extras = ExtrasArena::default();
    let mut arena = ElementArena::default();
    let mut object = Object::with_property_storage(
        Value::NULL,
        ValueVec::inline_property_storage(7),
        inline,
        &mut extras,
        &mut arena,
    );
    object.set_arguments_object(&mut extras, &mut arena);
    assert!(object.is_arguments_object(&extras));
    assert_eq!(object.shape(), 7);
    assert_eq!(object.inline_properties(&extras), Some(inline));

    let mut cloned = {
        let mut writer = crate::snapshot::Writer::new();
        object.write_snapshot(&mut writer, &extras, &arena).unwrap();
        let bytes = writer.finish();
        let mut reader = crate::snapshot::Reader::new(&bytes, None).unwrap();
        Object::read_snapshot(&mut reader, &mut extras, &mut arena).unwrap()
    };
    cloned.set_inline_property(&mut extras, &mut arena, 0, Value::integer(17));
    assert_eq!(
        cloned.inline_properties(&extras).unwrap()[0],
        Value::integer(17)
    );
    assert_eq!(
        object.inline_properties(&extras).unwrap()[0],
        Value::integer(11)
    );
    assert!(cloned.is_arguments_object(&extras));

    object.set_shape(19, &mut ValueArena::default(), &mut extras);
    assert_eq!(object.shape(), 19);
    assert!(object.is_arguments_object(&extras));
}

#[test]
fn prototype_references_round_trip_through_every_family() {
    for proto in [
        Value::NULL,
        Value::UNDEFINED,
        Value::heap(0),
        Value::heap(super::MAX_HEAP_CELLS as u32 - 1),
        Value::direct_object(0),
        Value::direct_object(super::PROTO_RECORD_WINDOW as u32 - 1),
        Value::direct_array(0),
        Value::direct_array(super::PROTO_RECORD_WINDOW as u32 - 1),
    ] {
        let mut object = Object::new(proto);
        assert_eq!(object.proto(), proto);
        let mut extras = ExtrasArena::default();
        let mut arena = ElementArena::default();
        object
            .mutation(&mut extras, &mut arena)
            .set_prototype(Value::NULL);
        object
            .mutation(&mut extras, &mut arena)
            .set_prototype(proto);
        assert_eq!(object.proto(), proto);
    }
}

#[test]
fn out_of_line_extras_keep_arena_storage_mode_and_integrity() {
    let mut extras = ExtrasArena::default();
    let mut arena = ElementArena::default();
    let mut properties = ValueVec::new();
    properties.set_extensible(false);
    let mut object = Object::with_property_storage(
        Value::NULL,
        properties,
        [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        &mut extras,
        &mut arena,
    );
    object.set_module_namespace(&mut extras, &mut arena);
    assert!(object.is_module_namespace(&extras));
    assert!(!object.properties(&extras).has_inline_property_storage());
    assert!(!object.is_extensible(&extras));
}
