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
        let (next_shape, slot) =
            vm.transition_slot_shape(shape, key, AddAttributes::data(attributes));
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

/// A declared element owns its descriptor. Only a named addition
/// consumes a shape and needs the ordinary extensibility proof.
enum DataAdd {
    Element(usize),
    Named(ShapeId),
}

enum StoreTarget {
    Replace(SlotIndex),
    Add(DataAdd),
}

/// An assignment keeps the checked receiver exclusively borrowed until the
/// write consumes the slot or publishes the addition. Cache lookup cannot
/// reenter the guest or change the layout on a miss.
struct CheckedStore<'vm, const CACHED: bool> {
    vm: &'vm mut Vm,
    object: Value,
    key: PropertyKey,
    shape: ShapeId,
    target: StoreTarget,
    layout: LayoutId,
}

impl<const CACHED: bool> CheckedStore<'_, CACHED> {
    #[inline]
    fn commit(self, value: Value) -> Result<Option<SlotIndex>, JsError> {
        let Self { vm, object, key, target, .. } = self;
        let slot = match target {
            StoreTarget::Replace(slot) => slot,
            StoreTarget::Add(add) => {
                return vm.publish_data_add(object, key, add, value, DEFAULT_DATA_ATTRIBUTES);
            }
        };
        // A deleted value can leave a physical slot. An uncached
        // assignment checks writability only for a live value. A cache
        // probe already required the slot descriptor to allow writes.
        let data = vm.object_data(object).expect("resolved receiver");
        if vm.heap.property_get(data, slot.index()).is_none() {
            vm.check_property_add(data, key)?;
        } else if !CACHED {
            vm.check_property_replace(object, key, slot)?;
        }
        vm.write_shape_slot(object, key, slot, value);
        Ok(Some(slot))
    }
}

impl Vm {
    /// Defines each of `rows` as a new own data property of `object` with `attributes`, in
    /// order, as `set_key_with_attributes` defines one: each run of rows whose keys the object
    /// lacks (`add_vacant_run`) lands as one run of adds. A row outside such a run is
    /// `set_key_with_attributes` itself. The values are held by the caller's roots until the
    /// run stores them; no guest code runs in between.
    pub(in crate::vm) fn define_data_rows(
        &mut self,
        object: Value,
        rows: &[(PropertyKey, Value)],
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        self.define_property_rows(
            object,
            rows,
            |vm, object| {
                let data = vm.object_data(object)?;
                data.is_extensible(vm.heap.extras_arena()).then(|| data.shape())
            },
            |_, _, &(key, value)| (key, value, attributes),
            |vm, _, &(key, value)| vm.set_key_with_attributes(object, key, value, attributes),
        )
    }

    /// Publish in order. Each maximal vacant run commits before the next
    /// observable definition, which can change the shape or stop the sequence.
    pub(in crate::vm) fn define_property_rows<R>(
        &mut self,
        object: Value,
        rows: &[R],
        shape: impl Fn(&Self, Value) -> Option<ShapeId>,
        project: impl Fn(&Self, usize, &R) -> (PropertyKey, Value, PropertyAttributes),
        define: impl Fn(&mut Self, usize, &R) -> Result<(), JsError>,
    ) -> Result<(), JsError> {
        let mut done = 0;
        while done < rows.len() {
            let taken = match shape(self, object) {
                Some(shape) => self.add_vacant_run(object, shape, &rows[done..], |vm, index, row| {
                    project(vm, done + index, row)
                }),
                None => 0,
            };
            if taken == 0 {
                define(self, done, &rows[done])?;
            }
            done += taken.max(1);
        }
        Ok(())
    }

    /// Adds the longest prefix of `rows` whose named keys the shape of the
    /// extensible `object` lacks, each as `VacantProperty::define` adds it, as one run of adds
    /// (`Heap::record_properties_add`) that publishes the object's shape once; how many rows
    /// it took. A row is a key, a data value, and its attributes: a data property, or an
    /// accessor the shape records as a slot getter or slot pair (whose slot holds the
    /// accessor, and whose row value is unused). Any other row ends the run.
    /// Project each row only when reached. The short shared borrow lets a row
    /// read its current root without holding a slice across shape mutations.
    fn add_vacant_run<R>(
        &mut self,
        object: Value,
        mut shape: ShapeId,
        rows: &[R],
        project: impl Fn(&Self, usize, &R) -> (PropertyKey, Value, PropertyAttributes),
    ) -> usize {
        let mut steps: smallvec::SmallVec<[crate::heap::PropertyAddStep; 16]> = smallvec::SmallVec::new();
        let mut keys: smallvec::SmallVec<[PropertyKey; 16]> = smallvec::SmallVec::new();
        let mut start = None;
        for (index, row) in rows.iter().enumerate() {
            let (key, value, attributes) = project(self, index, row);
            if !self.vacant_named_key(object, shape, key) {
                break;
            }
            let Some((next, slot, value)) = self.vacant_add_step(shape, key, value, attributes) else {
                break;
            };
            start.get_or_insert(slot.index());
            steps.push(crate::heap::PropertyAddStep { value, shape: next });
            keys.push(key);
            shape = next;
        }
        let Some(start) = start else {
            return 0;
        };
        let before = self.prototype_mutations_before_add();
        self.heap.record_properties_add(object, start, &steps, start + steps.len());
        for &key in &keys {
            self.note_meta_descriptor_write(object, key);
        }
        self.sync_prototype_nil_invalidation(&keys, before);
        steps.len()
    }

    /// The shape, slot and stored value of adding `key` to `shape` with `attributes` as one
    /// step of a run: a data property stores `value`; a slot-held accessor stores its
    /// function. `None` for any other accessor (`VacantProperty::define` adds it).
    fn vacant_add_step(
        &mut self,
        shape: ShapeId,
        key: PropertyKey,
        value: Value,
        attributes: PropertyAttributes,
    ) -> Option<(ShapeId, SlotIndex, Value)> {
        if let Some(data) = DataAttributes::of(attributes) {
            let (next, slot) = self.transition_slot_shape(shape, key, AddAttributes::data(data));
            return Some((next, slot, value));
        }
        // Only a getter alone, or one function as getter and setter, is its own slot value:
        // recording any other pair appends to the accessor table or allocates a pair cell.
        let getter = attributes.getter.filter(|_| attributes.accessor)?;
        if attributes.setter.is_some_and(|setter| setter != getter) {
            return None;
        }
        let add = AddAttributes::of(ShapeAttributes::record(attributes, &mut self.shape.accessors))?;
        let (next, slot) = self.transition_slot_shape(shape, key, add);
        Some((next, slot, getter))
    }

    fn vacant_named_key(&self, object: Value, shape: ShapeId, key: PropertyKey) -> bool {
        match key {
            PropertyKey::Private(..) => return false,
            PropertyKey::String(atom) if self.is_array_index_atom(atom) => return false,
            PropertyKey::String(atom)
                if self.heap.is_function_value(object) && !self.function_links_answer(atom) =>
            {
                return false;
            }
            _ => {}
        }
        self.property_shape_slot(shape, key).is_none()
            && !self.descriptors.contains_key(&(object, key))
    }

    pub(in crate::vm) fn vacant_property(
        &mut self,
        object: Value,
        key: PropertyKey,
    ) -> Option<VacantProperty<'_>> {
        let shape = self.uncached_define_shape(object)?;
        if !self.vacant_named_key(object, shape, key) {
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
        self.checked_store::<false>(object, key)?.commit(value).map(drop)
    }

    #[inline]
    fn checked_store<const CACHED: bool>(
        &mut self,
        object: Value,
        key: PropertyKey,
    ) -> Result<CheckedStore<'_, CACHED>, JsError> {
        let data = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?;
        let shape = data.shape();
        let slot = self.property_shape_slot(shape, key);
        let target = if let Some(slot) = slot {
            if CACHED {
                self.check_property_replace(object, key, slot)?;
            }
            StoreTarget::Replace(slot)
        } else {
            self.check_property_add(data, key)?;
            StoreTarget::Add(self.classify_data_add(data, key))
        };
        let layout = data.layout_id();
        Ok(CheckedStore { vm: self, object, key, shape, target, layout })
    }

    pub(in crate::vm::object) fn set_field_store_cached(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        let site = self.field_cache_index(site);
        let key = PropertyKey::string(atom);
        let store = self.checked_store::<true>(object, key)?;
        let shape = store.shape;
        if store.vm.try_cached_field_store(object, shape, value, site) {
            return Ok(());
        }
        let layout = store.layout;
        let added = matches!(store.target, StoreTarget::Add(_));
        let prototype = if added && store.vm.field_add_atom_eligible(atom) {
            store.vm.add_prototype_guard(object, key)
        } else {
            None
        };
        if let Some(slot) = store.commit(value)? {
            self.fill_field_store_cache(
                site,
                object,
                atom,
                (slot, added),
                (shape, layout),
                prototype,
            );
        }
        Ok(())
    }

    /// String and symbol definitions share the same shape transition. A fresh
    /// data slot is born with its final flags, with no intermediate descriptor.
    pub(in crate::vm) fn set_key_with_attributes(
        &mut self,
        object: Value,
        key: PropertyKey,
        value: Value,
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        if let Some(data) = DataAttributes::of(attributes)
            && let Some(receiver) = self.object_data(object)
            && self.property_shape_slot(receiver.shape(), key).is_none()
        {
            let target = self.data_add_target(receiver, key)?;
            return self.publish_data_add(object, key, target, value, data).map(drop);
        }
        self.set_shape_property(object, key, value)?;
        self.set_property_attributes(object, key, attributes);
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
        let receiver = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?;
        let target = self.data_add_target(receiver, key)?;
        self.publish_data_add(object, key, target, value, attributes).map(drop)
    }

    #[inline]
    fn data_add_target(&self, receiver: &Object, key: PropertyKey) -> Result<DataAdd, JsError> {
        let target = self.classify_data_add(receiver, key);
        if matches!(target, DataAdd::Named(_)) {
            self.check_property_add(receiver, key)?;
        }
        Ok(target)
    }

    fn publish_data_add(
        &mut self,
        object: Value,
        key: PropertyKey,
        target: DataAdd,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<Option<SlotIndex>, JsError> {
        match target {
            DataAdd::Element(index) => {
                self.create_element(index, object, value, attributes)?;
                Ok(None)
            }
            DataAdd::Named(shape) => {
                let vacant = VacantProperty { vm: self, object, key, shape };
                Ok(Some(vacant.data(value, attributes).1))
            }
        }
    }

    #[inline]
    fn classify_data_add(&self, receiver: &Object, key: PropertyKey) -> DataAdd {
        if let PropertyKey::String(atom) = key
            && self.is_array_index_atom(atom)
            && receiver.owns_indexed_store(self.heap.extras_arena())
            && let Some(index) =
                super::super::super::object_static::array_index(self.atom_name(atom))
        {
            return DataAdd::Element(index as usize);
        }
        DataAdd::Named(receiver.shape())
    }

    fn create_element(
        &mut self,
        index: usize,
        object: Value,
        value: Value,
        attributes: DataAttributes,
    ) -> Result<(), JsError> {
        let descriptor = DescriptorFields {
            writable: Some(attributes.writable),
            enumerable: Some(attributes.enumerable),
            configurable: Some(attributes.configurable),
            ..DescriptorFields::data(value)
        };
        self.define_array_property(object, index, descriptor)?;
        Ok(())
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
        self.check_property_add(self.object_data(object).expect("shaped object"), key)?;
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
        debug_assert!(attributes.accessor, "an accessor property has accessor attributes");
        let data = self
            .object_data(object)
            .ok_or_else(|| JsError("property write on non-object".into()))?;
        self.check_property_add(data, key)?;
        let shape = data.shape();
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
        let (added, slot) =
            self.transition_slot_shape(shape, key, AddAttributes::data(DEFAULT_DATA_ATTRIBUTES));
        let next_shape = self.append_cached_shape_transition(
            added,
            ShapeTransition::Descriptor { slot, attributes: recorded },
        );
        ((next_shape, slot), recorded)
    }
}
