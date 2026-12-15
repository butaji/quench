//! Payload-word tests of the object record.

use super::{ElementArena, Object};
use crate::heap::extras_arena::ExtrasArena;
use crate::value::Value;
use crate::value_vec::{INLINE_PROPERTY_COUNT, ValueVec};
use quench_edge::ShapeId;

#[test]
fn out_of_line_extras_preserve_inline_values_across_independent_heaps() {
    let mut heap = crate::heap::Heap::new();
    let inline = std::array::from_fn(|slot| Value::integer(11 + 2 * slot as i32));
    let (extras, arena) = heap.arenas_mut();
    let mut object = Object::with_property_storage(
        Value::NULL, ValueVec::inline_property_storage(ShapeId::from_raw(7)), inline, extras, arena,
    );
    object.set_arguments_object(extras, arena);
    assert!(object.is_arguments_object(extras));
    assert_eq!(object.shape(), 7);
    assert_eq!(object.inline_properties(extras), Some(inline));

    // An extras ID is local to its heap. Restore the arena along with its referring object.
    let value = heap.alloc_object(object);
    let mut restored = crate::heap::snapshot::tests::snapshot_round_trip(&heap);
    let (copy, _, extras, arena) = restored.object_arenas_mut(value).unwrap();
    copy.set_inline_property(extras, arena, 0, Value::integer(17));
    assert_eq!(copy.inline_properties(extras).unwrap()[0], Value::integer(17));
    assert!(copy.is_arguments_object(extras));

    let (object, properties, extras, _) = heap.object_arenas_mut(value).unwrap();
    assert_eq!(object.inline_properties(extras).unwrap()[0], Value::integer(11));
    object.set_shape(19, properties, extras);
    assert_eq!(object.shape(), 19);
    assert!(object.is_arguments_object(extras));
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

#[test]
fn indexed_storage_follows_the_receiver_protocol() {
    let mut extras = ExtrasArena::default();
    let mut elements = ElementArena::default();
    let mut arguments = Object::new(Value::NULL);
    assert!(arguments.owns_indexed_store(&extras));
    arguments.set_arguments_object(&mut extras, &mut elements);
    assert!(arguments.owns_indexed_store(&extras));

    let mut namespace = Object::new(Value::NULL);
    namespace.set_module_namespace(&mut extras, &mut elements);
    assert!(!namespace.owns_indexed_store(&extras));
    assert!(!Object::proxy(Value::NULL).owns_indexed_store(&extras));
}
