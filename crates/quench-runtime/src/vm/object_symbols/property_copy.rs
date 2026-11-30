//! Object symbol-keyed property: property copy.

use super::*;

impl Vm {
    pub(in crate::vm) fn copy_data_properties(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        source: Value,
        exclusions: Value,
    ) -> Result<(), JsError> {
        let excluded = self
            .heap
            .array_elements(exclusions)
            .map_or_else(Vec::new, |elements| elements.to_vec());
        self.copy_enumerable_properties(
            p,
            target,
            source,
            &excluded,
            PropertyCopyKind::CreateDataProperty,
        )
    }

    /// `copy_data_properties` when a plain copy (`copy_plain_properties`) answers it, or the
    /// source is null or undefined; `false`, before any effect, for any other copy.
    pub fn copy_plain_data_properties(&mut self, target: Value, source: Value, exclusions: Value) -> bool {
        if self.adopt_source_shape(target, source, exclusions) {
            return true;
        }
        if source.is_null() || source.is_undefined() {
            return true;
        }
        let excluded = self.heap.array_elements(exclusions).map_or_else(smallvec::SmallVec::new, |elements| {
            elements.iter().collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>()
        });
        self.copy_plain_properties(target, source, &excluded, PropertyCopyKind::CreateDataProperty)
    }

    pub(in crate::vm) fn copy_enumerable_properties(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        source: Value,
        excluded: &[Value],
        kind: PropertyCopyKind,
    ) -> Result<(), JsError> {
        if source.is_null() || source.is_undefined() {
            return Ok(());
        }
        let source = self.box_object(source)?;
        if self.copy_plain_properties(target, source, excluded, kind) {
            return Ok(());
        }
        let target = self.heap.root(target);
        let source = self.heap.root(source);
        let excluded = excluded
            .iter()
            .map(|key| self.heap.root(*key))
            .collect::<Vec<_>>();
        let mut keys = Vec::new();
        let outcome = (|| {
            keys = self
                .object_own_key_values(p, self.heap.root_value(source).unwrap())?
                .into_iter()
                .map(|key| self.heap.root(key))
                .collect();
            for key in &keys {
                if excluded.iter().any(|excluded| {
                    self.same_property_key(
                        self.heap.root_value(*excluded).unwrap(),
                        self.heap.root_value(*key).unwrap(),
                    )
                }) {
                    continue;
                }
                let enumerable = self.own_property_enumerable(
                    p,
                    self.heap.root_value(source).unwrap(),
                    self.heap.root_value(*key).unwrap(),
                )?;
                if enumerable != Some(true) {
                    continue;
                }
                let value = self.get_index(
                    p,
                    self.heap.root_value(source).unwrap(),
                    self.heap.root_value(*key).unwrap(),
                )?;
                let target = self.heap.root_value(target).unwrap();
                let key = self.heap.root_value(*key).unwrap();
                match kind {
                    PropertyCopyKind::Set => self.set_index_mode(p, target, key, value, true)?,
                    PropertyCopyKind::CreateDataProperty => self.define_property_or_throw(
                        p,
                        target,
                        key,
                        super::super::object_descriptors::PropertyDescriptorRecord::data(value),
                    )?,
                }
            }
            Ok(())
        })();
        for root in keys.into_iter().chain(excluded).chain([target, source]) {
            self.heap.release_root(root);
        }
        outcome
    }

    /// `copy_enumerable_properties` where every step is a slot read or a plain write: a source
    /// whose own enumerable properties are string-keyed data properties its shape lists
    /// (`shape_enumerable_slots`, and no symbol key), copied into an extensible ordinary
    /// target where each key is absent, or an own data property the copy may overwrite, and,
    /// for `Set`, no accessor or read-only property up the target's chain intercepts it. The
    /// copy then runs no guest code and cannot throw, so it gathers every value first and
    /// writes them in order. `false`, before any effect, leaves the copy to the general path.
    pub(in crate::vm) fn copy_plain_properties(
        &mut self,
        target: Value,
        source: Value,
        excluded: &[Value],
        kind: PropertyCopyKind,
    ) -> bool {
        // `Object.assign` onto an empty target takes the source's shape when no key could meet
        // `__proto__`, an accessor or a read-only property on the target's chain.
        let before = self.heap.object_record(target).map(|data| (data.shape(), data.proto(), data.was_used_as_prototype()));
        if matches!(kind, PropertyCopyKind::Set) && excluded.is_empty() && self.adopt_source_shape_for_set(target, source) {
            // The next copy of this source shape into such an empty target takes the memo
            // (`copy_into_fresh_empty`) rather than walking the chain for each key again: the
            // adoption proved the chain's keys plain, which holds under the cell made now.
            if let Some((target_shape, target_proto, false)) = before
                && let Some(shape) = self.object_data(target).map(Object::shape)
                && let Some(slots) = self.shape_enumerable_slots(source)
                && let Some(cell) = self.chain_cell_to_end(target_proto)
            {
                let words = self.plain_copy_words_epoch(shape, shape, &slots);
                let entry = super::super::shape_memo::PlainAssignShape { shape, cell, words };
                self.plain_assign_shapes.record(target_shape, (shape, target_proto), entry);
            }
            return true;
        }
        let Some(slots) = self.shape_enumerable_slots(source) else {
            return false;
        };
        let Some(data) = self.object_data(source) else {
            return false;
        };
        let Some(target_data) = self.heap.object_record(target) else {
            return false;
        };
        if !target_data.is_extensible()
            || target_data.is_arguments_object()
            || target_data.is_module_namespace()
            || target_data.has_side_descriptors()
            || self.shape_is_dictionary(target_data.shape())
        {
            return false;
        }
        let (target_shape, target_proto, source_shape) = (target_data.shape(), target_data.proto(), data.shape());
        // An empty target reaching the shape its first copy of such a source reached takes
        // its storage at once (`plain_copy_shapes`): that copy proved the source shape's
        // enumerable properties data properties, none symbol-keyed, and a spread needs no
        // more of an empty target.
        let memoizes = excluded.is_empty()
            && self.shapes[target_shape as usize].storage_len() == 0
            && !target_data.was_used_as_prototype();
        let memoized = match kind {
            PropertyCopyKind::CreateDataProperty => self.plain_copy_shapes.get(target_shape, source_shape),
            PropertyCopyKind::Set => self
                .plain_assign_shapes
                .get(target_shape, (source_shape, target_proto))
                .filter(|entry| entry.cell.holds())
                .map(|entry| entry.shape),
        };
        if memoizes && let Some(shape) = memoized {
            let mut values = smallvec::SmallVec::<[Value; PLAIN_COPY_INLINE_PROPERTIES]>::from_elem(Value::UNDEFINED, slots.len());
            if !self.read_shaped_values(data, &slots, &mut values) {
                return false;
            }
            self.initialize_plain_copy(target, shape, &values, slots.iter().map(|(atom, _)| *atom));
            return true;
        }
        // One shape fact, not a scan of its keys (private names count too, which only declines more).
        if self.shape_may_have_symbol_keys(source_shape) {
            return false;
        }
        // A rest pattern's excluded keys are strings or symbols; the source has no symbol key,
        // and a string no atom names is no key of it.
        let excluded = excluded
            .iter()
            .map(|key| self.heap.string(*key).and_then(|text| self.lookup_atom(text.host_string())))
            .collect::<smallvec::SmallVec<[Option<Atom>; PLAIN_COPY_INLINE_PROPERTIES]>>();
        let mut copies =
            smallvec::SmallVec::<[(Atom, Value, PlainCopyWrite); PLAIN_COPY_INLINE_PROPERTIES]>::new();
        // The target's record is one lookup for every key of the loop.
        let target_object = self.object_data(target);
        for (atom, slot) in slots.iter() {
            if excluded.contains(&Some(*atom)) {
                continue;
            }
            let slot = *slot as usize;
            if self.slot_attributes(data, slot).is_none_or(|attributes| attributes.accessor) {
                return false;
            }
            let Some(value) = self.heap.property_get(data, slot) else {
                return false;
            };
            let key = PropertyKey::string(*atom);
            let write = match self.property_shape_slot(target_shape, key) {
                Some(slot) => {
                    let Some(attributes) = target_object.and_then(|object| self.slot_attributes(object, slot)) else {
                        return false;
                    };
                    // CreateDataProperty keeps a default data property's attributes; `Set` writes
                    // any own writable data property.
                    let writable = !attributes.accessor && attributes.writable;
                    let keeps = kind == PropertyCopyKind::Set
                        || (attributes.enumerable && attributes.configurable);
                    if !writable || !keeps || self.method_caches_may_name(*atom) {
                        return false;
                    }
                    PlainCopyWrite::Slot(slot)
                }
                None => {
                    if kind == PropertyCopyKind::Set && self.chain_intercepts_set(target_proto, key) {
                        return false;
                    }
                    PlainCopyWrite::Add
                }
            };
            copies.push((*atom, value, write));
        }
        if memoizes && let Some(shape) = self.plain_copy_shapes.get(target_shape, source_shape) {
            let values = copies
                .iter()
                .map(|(_, value, _)| *value)
                .collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>();
            self.initialize_plain_copy(target, shape, &values, copies.iter().map(|(atom, _, _)| *atom));
            return true;
        }
        for (atom, value, write) in copies {
            match write {
                PlainCopyWrite::Slot(slot) => self.heap.property_set(target, slot, value),
                PlainCopyWrite::Add => {
                    if self
                        .create_shape_data_property(target, PropertyKey::string(atom), value, DEFAULT_DATA_ATTRIBUTES)
                        .is_err()
                    {
                        unreachable!("an extensible ordinary target accepts a new data property");
                    }
                }
            }
        }
        if memoizes && let Some(shape) = self.object_data(target).map(Object::shape) {
            self.plain_copy_shapes.record(target_shape, source_shape, shape);
            // The target is no prototype, so its adds changed no layout of the chain the copy
            // walked, which holds under the cell made now (each link marked a prototype first).
            if kind == PropertyCopyKind::Set
                && let Some(cell) = self.chain_cell_to_end(target_proto)
            {
                let words = self.plain_copy_words_epoch(source_shape, shape, &slots);
                let entry = super::super::shape_memo::PlainAssignShape { shape, cell, words };
                self.plain_assign_shapes.record(target_shape, (source_shape, target_proto), entry);
            }
        }
        true
    }

    /// Gives an empty `target` the properties `values` of `atoms` under `shape`, the shape their
    /// adds in order reach (`plain_copy_shapes`).
    pub(in crate::vm) fn initialize_plain_copy(&mut self, target: Value, shape: u32, values: &[Value], atoms: impl Iterator<Item = Atom>) {
        self.heap.initialize_object_properties(target, shape, values);
        self.note_plain_copy_atoms(target, atoms);
    }

    /// Invalidates the method caches that a plain copy's adds of `atoms` to `target` may name.
    pub(in crate::vm) fn note_plain_copy_atoms(&mut self, target: Value, atoms: impl Iterator<Item = Atom>) {
        for atom in atoms {
            if self.method_caches_may_name(atom) {
                self.invalidate_method_caches_for_prototype_add(target, atom);
            }
        }
    }

    /// The owner epoch under which the source's `slots`, a shape's whole storage in order, encode as
    /// the words of `shape` (`Heap::slot_encodings_match`); `None` where the slots are not contiguous
    /// or some slot's encoding differs.
    pub(super) fn plain_copy_words_epoch(&self, source_shape: u32, shape: u32, slots: &EnumerableSlots) -> Option<u64> {
        (slots.contiguous() && self.heap.slot_encodings_match(source_shape, shape, slots.len()))
            .then(|| self.heap.slot_encoding_epoch())
    }

    /// Reads the values of `slots` of `data` into `values`, one per slot in order (`values` holds
    /// as many as `slots`). `slots` came from `shape_enumerable_slots`, so `data` is a shaped
    /// object outside dictionary storage whose listed slots all exist and none is deleted; a
    /// contiguous `slots` reads the storage's first values in order. `false` for a read the
    /// storage declines, before any value is used.
    pub(in crate::vm) fn read_shaped_values(&self, data: &Object, slots: &EnumerableSlots, values: &mut [Value]) -> bool {
        values.iter_mut().enumerate().all(|(index, value)| {
            let slot = if slots.contiguous() { index } else { slots[index].1 as usize };
            // SAFETY: `slots` lists slots of `data`'s non-dictionary shape, which the shape
            // guarantees exist, so the shaped read is in bounds and undeleted.
            match unsafe { self.heap.property_get_shaped(data, slot) } {
                Some(read) => {
                    *value = read;
                    true
                }
                None => false,
            }
        })
    }
}
