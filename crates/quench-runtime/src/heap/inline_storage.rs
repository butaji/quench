//! An object's inline property values leaving their payload word for the arena.
use quench_rows::ShapeId;

use super::cell::Object;
use super::extras_arena::ExtrasArena;
use super::{ElementArena, Heap, ValueArena};
use crate::Value;
use crate::value_vec::INLINE_PROPERTY_COUNT;
use quench_edge::ShapeId;

impl Heap {
    /// Moves `object`'s inline property values to the arena, as a store its payload word
    /// cannot hold does, so each slot has an address native code can write
    /// (`flat_property_mut_ptr_unchecked`). It may grow the arena: take no slot address first.
    pub fn spill_inline_properties(&mut self, object: Value) {
        let Some((data, properties, extras, elements)) = self.object_arenas_mut(object) else {
            return;
        };
        let length = properties.len(data.properties(extras));
        let Some(values) = data.inline_properties(extras).filter(|_| length > 0) else {
            return;
        };
        let shape = data.shape();
        widen_inline_storage(data, properties, extras, elements, shape, length, 0, values[0]);
    }

    #[cold]
    pub(super) fn widen_inline_property(&mut self, object: Value, slot: usize, value: Value) {
        let (data, properties, extras, elements) = self
            .object_arenas_mut(object)
            .expect("property owner is an object");
        let length = properties.len(data.properties(extras));
        let shape = data.shape();
        widen_inline_storage(data, properties, extras, elements, shape, length, slot, value);
    }
}

/// Moves `data`'s inline values into an arena range of `shape`, `length` values long, with
/// `value` at `slot`: the store its payload word cannot hold (`Object::store_inline_narrow`).
pub(super) fn widen_inline_storage(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    shape: ShapeId,
    length: usize,
    slot: usize,
    value: Value,
) {
    let mut values = data.inline_properties(extras).expect("inline storage");
    values[slot] = value;
    let moved = properties.with_values(shape, &values[..length]);
    let previous = data.replace_property_storage(
        moved,
        [Value::UNDEFINED; INLINE_PROPERTY_COUNT],
        properties,
        extras,
        elements,
    );
    properties.release(previous);
}
