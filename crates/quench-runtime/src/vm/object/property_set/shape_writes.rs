//! Writes that create or overwrite a shape-backed own property: the checked store of an existing
//! slot, and the data and accessor adds that extend the object's shape.

use quench_rows::ShapeId;

use super::*;
use quench_edge::ShapeId;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn set_shape_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        let (slot, old) = {
            let data = self
                .object_data(object)
                .ok_or_else(|| JsError("property write on non-object".into()))?;
            let slot = self.property_shape_slot(data.shape(), key);
            let old = slot.and_then(|slot| self.heap.property_get(data, slot.index()));
            (slot, old)
        };
        self.check_property_key_write(object, key, old.is_some())?;
        match slot {
            Some(slot) => self.write_shape_slot(object, key, slot, value),
            None => return self.create_shape_property(object, key, value),
        }
        Ok(())
    }

    /// Create a shape-backed property after proving its absence.
    #[inline]
    pub(super) fn create_shape_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        self.create_shape_data_property(object, key, value, DEFAULT_DATA_ATTRIBUTES)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn create_shape_data_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<(), JsError> {
        // Under string coercion a canonical index names an element.
        if let PropertyKey::String(atom) = key
            && self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            && self.is_element_store_owner(object)
            && let Some(index) = super::super::super::object_static::array_index(self.atom_name(atom))
        {
            let descriptor = crate::api::DescriptorFields {
                writable: Some(attributes.writable),
                enumerable: Some(attributes.enumerable),
                configurable: Some(attributes.configurable),
                ..crate::api::DescriptorFields::data(value)
            };
            return self.define_array_property(object, index as usize, descriptor).map(drop);
        }
        self.add_named_data_property(object, key, value, attributes)
    }

    /// The key has already been classified as a name. Typed string keys
    /// reach this step directly, including strings spelling array indices.
    pub(in crate::vm) fn add_named_data_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<(), JsError> {
        let shape = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?
            .shape();
        self.add_shape_data_slot(object, shape, key, value, attributes)
    }

    /// Adds an absent named key to the receiver's known shape. Key classification
    /// is complete, so a numeric spelling here still denotes a name.
    pub(in crate::vm) fn add_shape_data_slot(
        &mut self,
        object: Value,
        shape: ShapeId,
        key: PropertyKey,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<(), JsError> {
        self.check_property_key_write(object, key, false)?;
        let next_shape = self.transition_data_property_shape(shape, key, attributes);
        let before = self.prototype_mutations_before_add();
        self.heap.property_add(object, value, next_shape);
        self.note_meta_descriptor_write(object, key);
        self.sync_prototype_nil_invalidation(key, before);
        Ok(())
    }

    /// A new accessor property, reaching the shape `set_shape_property` then
    /// `set_property_attributes` would: the default data add, then the descriptor transition
    /// of its slot, without looking the just-added slot up again or writing it twice.
    /// Re-exports (`__createBinding`, `__export`) define these by the thousand.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn create_shape_accessor_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        debug_assert!(
            attributes.accessor,
            "an accessor property has accessor attributes"
        );
        let shape = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?
            .shape();
        self.check_property_key_write(object, key, false)?;
        let (next_shape, recorded) = self.accessor_add_transition(shape, key, attributes);
        let value = self.slot_accessor_value(attributes, recorded);
        let before = self.prototype_mutations_before_add();
        self.heap.property_add(object, value, next_shape);
        // A getter and setter pair is held by the shape's accessor table, not by the slot, so
        // the add's store passes no barrier for it: the owner is logged as a descriptor
        // transition logs it, or a minor collection frees the young functions.
        if recorded.table_accessors() {
            self.heap.write_barrier(object);
        }
        self.sync_prototype_nil_invalidation(key, before);
        Ok(())
    }

    /// The shape an accessor added at `key` to the object of `shape` takes, with the recorded
    /// attributes its slot value is made from.
    fn accessor_add_transition(
        &mut self,
        shape: ShapeId,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) -> (u32, ShapeAttributes) {
        let slot = u32::try_from(self.shapes[shape.index()].storage_len())
            .expect("object property index exceeds u32");
        let added = self.transition_data_property_shape(shape, key, DEFAULT_DATA_ATTRIBUTES);
        let recorded = ShapeAttributes::record(attributes, &mut self.shape.accessors);
        let next_shape = self.append_cached_shape_transition(
            added,
            ShapeTransition::Descriptor {
                slot,
                attributes: recorded,
            },
        );
        (next_shape, recorded)
    }
}
