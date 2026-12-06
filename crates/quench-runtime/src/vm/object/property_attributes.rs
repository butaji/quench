//! Changing the attributes of an existing own property: redescribing slots, accessor slot storage, and removal.

use super::*;

impl Vm {
    pub fn set_property_attributes(
        &mut self,
        object: Value,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) {
        if let Some((shape, slot)) = self.object_property_slot(object, key) {
            let current =
                self.slot_attributes(self.object_data(object).expect("shaped object"), slot);
            if current == Some(attributes) {
                return;
            }
            let recorded =
                ShapeAttributes::record(attributes, &mut self.shape_state.shape_accessors);
            let next_id = self.append_cached_shape_transition(
                shape,
                ShapeTransition::Descriptor {
                    slot: slot as u32,
                    attributes: recorded,
                },
            );
            self.core.heap.set_object_shape(object, next_id);
            self.store_accessor_slot(object, slot, current, attributes, recorded);
            self.invalidate_method_caches_for_key(key);
            return;
        }
        self.insert_descriptor(object, key, attributes);
        self.invalidate_field_caches();
        self.invalidate_method_caches_for_key(key);
    }

    /// The own attributes each key of `update_property_attributes` holds on `object` (of the shape
    /// `original`), with the slot that holds it, if any.
    pub(super) fn current_key_attributes(
        &self,
        object: Value,
        original: u32,
        keys: &[PropertyKey],
    ) -> Vec<(PropertyKey, Option<usize>, PropertyAttributes)> {
        keys.iter()
            .map(|&key| {
                let slot = self.property_shape_slot(original, key);
                let current = slot
                    .and_then(|slot| self.slot_attributes(self.object_data(object)?, slot))
                    .or_else(|| self.property_attributes(object, key))
                    .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
                (key, slot, current)
            })
            .collect::<Vec<_>>()
    }

    /// The shape `update_property_attributes` moves `object` to, from `shape`, when the own slot
    /// `slot` of `key` changes its attributes from `current` to `attributes`.
    pub(super) fn redescribe_slot(
        &mut self,
        object: Value,
        shape: u32,
        key: PropertyKey,
        slot: usize,
        current: PropertyAttributes,
        attributes: PropertyAttributes,
    ) -> u32 {
        let recorded = ShapeAttributes::record(attributes, &mut self.shape_state.shape_accessors);
        let next = self.append_cached_shape_transition(
            shape,
            ShapeTransition::Descriptor {
                slot: slot as u32,
                attributes: recorded,
            },
        );
        self.store_accessor_slot(object, slot, Some(current), attributes, recorded);
        self.invalidate_method_caches_for_key(key);
        next
    }

    /// `set_property_attributes` of each of `keys` (distinct) to `update` of its current
    /// attributes. A descriptor transition moves no slot and changes no other key, so every
    /// slot and current attribute set is read from the shape the object starts with, and the
    /// transitions then append without a lookup on each intermediate shape.
    pub(in crate::vm) fn update_property_attributes(
        &mut self,
        object: Value,
        keys: &[PropertyKey],
        update: impl Fn(PropertyAttributes) -> PropertyAttributes,
    ) {
        let Some(original) = self.object_data(object).map(Object::shape) else {
            return;
        };
        let resolved = self.current_key_attributes(object, original, keys);
        let mut shape = original;
        // Field caches read descriptors held outside shapes; one invalidation after the
        // loop covers every key it records, since nothing reads the caches meanwhile.
        let mut recorded_descriptors = false;
        for (key, slot, current) in resolved {
            let attributes = update(current);
            match slot {
                Some(_) if attributes == current => {}
                Some(slot) => {
                    shape = self.redescribe_slot(object, shape, key, slot, current, attributes);
                }
                None => {
                    self.insert_descriptor(object, key, attributes);
                    recorded_descriptors = true;
                    self.invalidate_method_caches_for_key(key);
                }
            }
        }
        if recorded_descriptors {
            self.invalidate_field_caches();
        }
        if shape != original {
            self.core.heap.set_object_shape(object, shape);
        }
    }

    pub(in crate::vm) fn remove_property_attributes(&mut self, object: Value, key: PropertyKey) {
        if let Some((shape, slot)) = self.object_property_slot(object, key) {
            let current =
                self.slot_attributes(self.object_data(object).expect("shaped object"), slot);
            self.store_accessor_slot(
                object,
                slot,
                current,
                DEFAULT_PROPERTY_ATTRIBUTES,
                DEFAULT_SHAPE_ATTRIBUTES,
            );
            let next_id = self.append_cached_shape_transition(
                shape,
                ShapeTransition::Descriptor {
                    slot: slot as u32,
                    attributes: DEFAULT_SHAPE_ATTRIBUTES,
                },
            );
            self.core.heap.set_object_shape(object, next_id);
            self.invalidate_method_caches_for_key(key);
            return;
        }
        if self
            .object_tables
            .descriptors
            .remove(&(object, key))
            .is_some()
        {
            self.invalidate_field_caches();
            self.invalidate_method_caches_for_key(key);
        }
    }

    /// Keeps the slot of `object`'s property at `slot` as its new `attributes` need it: an
    /// accessor's slot holds its getter, its pair cell or `undefined` (`slot_accessor_value`),
    /// and a data property made
    /// from an accessor starts as `undefined` (ValidateAndApplyPropertyDescriptor).
    pub(super) fn store_accessor_slot(
        &mut self,
        object: Value,
        slot: usize,
        current: Option<PropertyAttributes>,
        attributes: PropertyAttributes,
        recorded: ShapeAttributes,
    ) {
        let value = if recorded.slot_accessors()
            || attributes.accessor
            || current.is_some_and(|current| current.accessor)
        {
            self.slot_accessor_value(attributes, recorded)
        } else {
            return;
        };
        self.core.heap.property_set(object, slot, value);
    }
}
