//! Writes that create or overwrite a shape-backed own property: the checked store of an existing
//! slot, and the data and accessor adds that extend the object's shape.

use super::*;
use crate::api::DescriptorFields;
use quench_edge::ShapeId;

/// The exclusive borrow holds the proof of absence and extensibility until the
/// one write consumes it. No intervening callback can change the source shape.
pub(in crate::vm) struct VacantProperty<'vm> {
    vm: &'vm mut Vm,
    object: Value,
    key: PropertyKey,
    shape: ShapeId,
}

impl VacantProperty<'_> {
    pub(in crate::vm) fn define(self, descriptor: DescriptorFields<Value>) {
        let attributes = descriptor.fold_attributes(DEFAULT_PROPERTY_ATTRIBUTES, true);
        match DataAttributes::of(attributes) {
            Some(data) => {
                self.data(descriptor.value.unwrap_or(Value::UNDEFINED), data);
            }
            None => self.accessor(attributes),
        }
    }

    pub(in crate::vm) fn data(
        self,
        value: Value,
        attributes: DataAttributes,
    ) -> (ShapeId, SlotIndex) {
        let Self { vm, object, key, shape } = self;
        let (next_shape, slot) = vm.transition_slot_shape(shape, key, AddAttributes::data(attributes));
        let before = vm.prototype_mutations_before_add();
        vm.heap.record_property_add_at(object, slot, value, next_shape);
        vm.note_meta_descriptor_write(object, key);
        vm.sync_prototype_nil_invalidation(&[key], before);
        (next_shape, slot)
    }

    fn accessor(self, attributes: PropertyAttributes) {
        let Self { vm, object, key, shape } = self;
        let ((next_shape, slot), recorded) = vm.accessor_add_transition(shape, key, attributes);
        let value = vm.slot_accessor_value(attributes, recorded);
        let before = vm.prototype_mutations_before_add();
        vm.heap.record_property_add_at(object, slot, value, next_shape);
        // A getter and setter pair is held by the shape's accessor table, not by the slot, so
        // the add's store passes no barrier for it: the owner is logged as a descriptor
        // transition logs it, or a minor collection frees the young functions.
        if recorded.table_accessors() {
            vm.heap.write_barrier(object);
        }
        vm.sync_prototype_nil_invalidation(&[key], before);
    }
}

impl Vm {
    /// Defines each of `rows` as a new own data property of `object` with `attributes`, in
    /// order, as `set_key_with_attributes` defines one: each run of rows whose keys the object
    /// lacks (`vacant_run`) takes its shape transitions first and lands as one run of adds
    /// (`Heap::record_properties_add`), which publishes the object's shape once. A row outside
    /// such a run is `set_key_with_attributes` itself. The values are held by the caller's
    /// roots until the run stores them; no guest code runs in between.
    pub(in crate::vm) fn define_data_rows(
        &mut self,
        object: Value,
        rows: &[(PropertyKey, Value)],
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        let mut rest = rows;
        while let Some(&(key, value)) = rest.first() {
            let taken = self.add_vacant_run(object, rest, attributes);
            if taken == 0 {
                self.set_key_with_attributes(object, key, value, attributes)?;
            }
            rest = &rest[taken.max(1)..];
        }
        Ok(())
    }

    /// Adds the longest prefix of `rows` whose named keys the shape of the extensible `object`
    /// lacks, as `set_key_with_attributes` adds each of them, as one run of data adds; how many
    /// rows it took.
    fn add_vacant_run(
        &mut self,
        object: Value,
        rows: &[(PropertyKey, Value)],
        attributes: PropertyAttributes,
    ) -> usize {
        let Some(data_attributes) = DataAttributes::of(attributes) else {
            return 0;
        };
        let Some(data) = self.object_data(object) else {
            return 0;
        };
        if !data.is_extensible(self.heap.extras_arena()) {
            return 0;
        }
        let mut shape = data.shape();
        let mut steps: smallvec::SmallVec<[crate::heap::PropertyAddStep; 16]> = smallvec::SmallVec::new();
        let mut start = None;
        for &(key, value) in rows {
            let named = match key {
                PropertyKey::Private(..) => false,
                PropertyKey::String(atom) => !self.is_array_index_atom(atom),
                _ => true,
            };
            if !named || self.property_shape_slot(shape, key).is_some() {
                break;
            }
            let (next, slot) = self.transition_slot_shape(shape, key, AddAttributes::data(data_attributes));
            start.get_or_insert(slot.index());
            steps.push(crate::heap::PropertyAddStep { value, shape: next });
            shape = next;
        }
        let Some(start) = start else {
            return 0;
        };
        let before = self.prototype_mutations_before_add();
        self.heap.record_properties_add(object, start, &steps, start + steps.len());
        let keys: smallvec::SmallVec<[PropertyKey; 16]> = rows[..steps.len()].iter().map(|&(key, _)| key).collect();
        for &key in &keys {
            self.note_meta_descriptor_write(object, key);
        }
        self.sync_prototype_nil_invalidation(&keys, before);
        steps.len()
    }


    pub(in crate::vm) fn vacant_property(
        &mut self,
        object: Value,
        key: PropertyKey,
    ) -> Option<VacantProperty<'_>> {
        match key {
            PropertyKey::Private(..) => return None,
            PropertyKey::String(atom) if self.is_array_index_atom(atom) => return None,
            _ => {}
        }
        let shape = self.ordinary_define_shape(object)?;
        if self.property_shape_slot(shape, key).is_some() || self.descriptors.contains_key(&(object, key)) {
            return None;
        }
        Some(VacantProperty { vm: self, object, key, shape })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn set_shape_property(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<(), JsError> {
        self.store_property_slot(object, key, value).map(drop)
    }

    /// Only a shape-backed write produces a slot for a field cache. An indexed
    /// write publishes its descriptor in the element store instead.
    pub(in crate::vm::object) fn store_property_slot(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
    ) -> Result<Option<SlotIndex>, JsError> {
        let (shape, slot, old) = {
            let data = self
                .object_data(object)
                .ok_or_else(|| JsError("property write on non-object".into()))?;
            let shape = data.shape();
            let slot = self.property_shape_slot(shape, key);
            let old = slot.and_then(|slot| self.heap.property_get(data, slot.index()));
            (shape, slot, old)
        };
        self.check_property_key_write(object, key, old.is_some())?;
        if let Some(slot) = slot {
            self.write_shape_slot(object, key, slot, value);
            return Ok(Some(slot));
        }
        self.create_data_on_shape(object, shape, key, value, DEFAULT_DATA_ATTRIBUTES)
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
        let shape = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?
            .shape();
        self.create_data_on_shape(object, shape, key, value, attributes)
            .map(drop)
    }

    /// Carry the shape that proved absence through key classification. Only a
    /// named key consumes the shape, as indexed storage owns its own descriptor.
    pub(super) fn create_data_on_shape(
        &mut self,
        object: Value,
        shape: ShapeId,
        key: PropertyKey,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<Option<SlotIndex>, JsError> {
        // Under string coercion a canonical index names an element.
        if let PropertyKey::String(atom) = key
            && self.is_array_index_atom(atom)
            && self.is_element_store_owner(object)
            && let Some(index) = super::super::super::object_static::array_index(self.atom_name(atom))
        {
            let descriptor = crate::api::DescriptorFields {
                writable: Some(attributes.writable),
                enumerable: Some(attributes.enumerable),
                configurable: Some(attributes.configurable),
                ..crate::api::DescriptorFields::data(value)
            };
            self.define_array_property(object, index as usize, descriptor)?;
            return Ok(None);
        }
        self.add_shape_data_slot(object, shape, key, value, attributes)
            .map(Some)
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
    ) -> Result<SlotIndex, JsError> {
        self.check_property_key_write(object, key, false)?;
        let vacant = VacantProperty { vm: self, object, key, shape };
        let (_, slot) = vacant.data(value, attributes);
        Ok(slot)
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
        VacantProperty { vm: self, object, key, shape }.accessor(attributes);
        Ok(())
    }

    /// The shape an accessor added at `key` to the object of `shape` takes, with the recorded
    /// attributes its slot value is made from.
    fn accessor_add_transition(
        &mut self,
        shape: ShapeId,
        key: PropertyKey,
        attributes: PropertyAttributes,
    ) -> ((ShapeId, SlotIndex), ShapeAttributes) {
        let recorded = ShapeAttributes::record(attributes, &mut self.shape.accessors);
        if let Some(add) = AddAttributes::of(recorded) {
            return (self.transition_slot_shape(shape, key, add), recorded);
        }
        let (added, slot) = self.transition_slot_shape(shape, key, AddAttributes::data(DEFAULT_DATA_ATTRIBUTES));
        let next_shape = self.append_cached_shape_transition(
            added,
            ShapeTransition::Descriptor {
                slot,
                attributes: recorded,
            },
        );
        ((next_shape, slot), recorded)
    }
}
