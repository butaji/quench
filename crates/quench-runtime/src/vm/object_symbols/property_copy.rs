//! Object symbol-keyed property: property copy.

use super::*;

/// The shapes a plain copy reads off its target and source before it writes: the target's
/// shape and prototype, the source's shape, and whether the copy memoizes (an empty target and
/// no excluded key).
#[derive(Clone, Copy)]
struct PlainCopyShapes {
    target_shape: u32,
    target_proto: Value,
    source_shape: u32,
    memoizes: bool,
}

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
    pub fn copy_plain_data_properties(
        &mut self,
        target: Value,
        source: Value,
        exclusions: Value,
    ) -> bool {
        if self.adopt_source_shape(target, source, exclusions) {
            return true;
        }
        if source.is_null() || source.is_undefined() {
            return true;
        }
        let excluded =
            self.heap
                .array_elements(exclusions)
                .map_or_else(smallvec::SmallVec::new, |elements| {
                    elements
                        .iter()
                        .collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>()
                });
        self.copy_plain_properties(
            target,
            source,
            &excluded,
            PropertyCopyKind::CreateDataProperty,
        )
    }

    #[quench_macros::test_visible]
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
            self.copy_enumerable_keys(p, target, source, &excluded, kind, &keys)
        })();
        for root in keys.into_iter().chain(excluded).chain([target, source]) {
            self.heap.release_root(root);
        }
        outcome
    }

    /// The per-key step of `copy_enumerable_properties`: each rooted own key of the source that
    /// is not excluded and is enumerable is read and written to the rooted target, in order.
    fn copy_enumerable_keys(
        &mut self,
        p: &ResidualProgram,
        target: crate::heap::RootId,
        source: crate::heap::RootId,
        excluded: &[crate::heap::RootId],
        kind: PropertyCopyKind,
        keys: &[crate::heap::RootId],
    ) -> Result<(), JsError> {
        for key in keys {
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
            self.write_enumerable_copy(p, kind, target, key, value)?;
        }
        Ok(())
    }

    /// Writes one copied property of `copy_enumerable_properties`: a `Set`, or a define that throws.
    fn write_enumerable_copy(
        &mut self,
        p: &ResidualProgram,
        kind: PropertyCopyKind,
        target: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        match kind {
            PropertyCopyKind::Set => self.set_index_mode(p, target, key, value, true)?,
            PropertyCopyKind::CreateDataProperty => self.define_property_or_throw(
                p,
                target,
                key,
                super::super::object_descriptors::PropertyDescriptorRecord::data(value),
            )?,
        }
        Ok(())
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
        let before = self
            .heap
            .object_record(target)
            .map(|data| (data.shape(), data.proto(), data.was_used_as_prototype()));
        if matches!(kind, PropertyCopyKind::Set)
            && excluded.is_empty()
            && self.adopt_source_shape_for_set(target, source)
        {
            self.memoize_adopted_set_copy(target, source, before);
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
        if !self.plain_copy_accepts_target(target_data) {
            return false;
        }
        let shapes = self.plain_copy_shapes_of(target_data, data.shape(), excluded);
        self.copy_plain_slots(target, source, &slots, excluded, kind, shapes)
    }

    /// The shapes of a plain copy of a source of `source_shape` into `target_data`. The copy
    /// memoizes when the target is empty and no key is excluded: an empty target reaching the
    /// shape its first copy of such a source reached takes its storage at once (`plain_copy_shapes`),
    /// because that copy proved the source shape's enumerable properties data properties, none
    /// symbol-keyed, and a spread needs no more of an empty target.
    fn plain_copy_shapes_of(
        &self,
        target_data: &Object,
        source_shape: u32,
        excluded: &[Value],
    ) -> PlainCopyShapes {
        let target_shape = target_data.shape();
        PlainCopyShapes {
            target_shape,
            target_proto: target_data.proto(),
            source_shape,
            memoizes: excluded.is_empty()
                && self.shapes[target_shape as usize].storage_len() == 0
                && !target_data.was_used_as_prototype(),
        }
    }

    /// The rest of `copy_plain_properties` once the target takes plain adds or overwrites: a
    /// memoized shape, else each enumerable slot of `source` written in order.
    fn copy_plain_slots(
        &mut self,
        target: Value,
        source: Value,
        slots: &EnumerableSlots,
        excluded: &[Value],
        kind: PropertyCopyKind,
        shapes: PlainCopyShapes,
    ) -> bool {
        let memoized = self.plain_copy_memoized_shape(kind, shapes);
        if shapes.memoizes
            && let Some(shape) = memoized
        {
            return self.initialize_memoized_copy(target, source, slots, shape);
        }
        // One shape fact, not a scan of its keys (private names count too, which only declines more).
        if self.shape_may_have_symbol_keys(shapes.source_shape) {
            return false;
        }
        let Some(copies) = self.plain_copy_writes(target, source, slots, excluded, kind, shapes)
        else {
            return false;
        };
        if shapes.memoizes
            && let Some(shape) = self
                .plain_copy_shapes
                .get(shapes.target_shape, shapes.source_shape)
        {
            let values = copies
                .iter()
                .map(|(_, value, _)| *value)
                .collect::<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>>();
            self.initialize_plain_copy(
                target,
                shape,
                &values,
                copies.iter().map(|(atom, _, _)| *atom),
            );
            return true;
        }
        for (atom, value, write) in copies {
            self.write_plain_copy(target, atom, value, write);
        }
        if shapes.memoizes
            && let Some(shape) = self.object_data(target).map(Object::shape)
        {
            self.record_plain_copy_memo(shapes, kind, shape, slots);
        }
        true
    }

    /// Whether a plain copy may add to `target_data`: an extensible ordinary record of a
    /// non-dictionary shape, not an arguments object, module namespace or one with side
    /// descriptors.
    fn plain_copy_accepts_target(&self, target_data: &Object) -> bool {
        target_data.is_extensible()
            && !target_data.is_arguments_object()
            && !target_data.is_module_namespace()
            && !target_data.has_side_descriptors()
            && !self.shape_is_dictionary(target_data.shape())
    }

    /// The shape a plain copy of this source shape into this target shape reached before, from
    /// `plain_copy_shapes` for an add, or from `plain_assign_shapes` for a `Set` whose chain holds.
    fn plain_copy_memoized_shape(
        &self,
        kind: PropertyCopyKind,
        shapes: PlainCopyShapes,
    ) -> Option<u32> {
        match kind {
            PropertyCopyKind::CreateDataProperty => self
                .plain_copy_shapes
                .get(shapes.target_shape, shapes.source_shape),
            PropertyCopyKind::Set => self
                .plain_assign_shapes
                .get(
                    shapes.target_shape,
                    (shapes.source_shape, shapes.target_proto),
                )
                .filter(|entry| entry.cell.holds())
                .map(|entry| entry.shape),
        }
    }

    /// Gives the empty `target` the values of the source's `slots` under `shape`, as a memoized
    /// plain copy does; `false`, before any effect, when the storage declines a read.
    fn initialize_memoized_copy(
        &mut self,
        target: Value,
        source: Value,
        slots: &EnumerableSlots,
        shape: u32,
    ) -> bool {
        let Some(data) = self.object_data(source) else {
            return false;
        };
        let mut values = smallvec::SmallVec::<[Value; PLAIN_COPY_INLINE_PROPERTIES]>::from_elem(
            Value::UNDEFINED,
            slots.len(),
        );
        if !self.read_shaped_values(data, slots, &mut values) {
            return false;
        }
        self.initialize_plain_copy(target, shape, &values, slots.iter().map(|(atom, _)| *atom));
        true
    }

    /// Each enumerable slot of the source, in order, with the value it reads and the write it
    /// makes into `target`; `None` where a read or a write is not plain.
    fn plain_copy_writes(
        &self,
        target: Value,
        source: Value,
        slots: &EnumerableSlots,
        excluded: &[Value],
        kind: PropertyCopyKind,
        shapes: PlainCopyShapes,
    ) -> Option<smallvec::SmallVec<[(Atom, Value, PlainCopyWrite); PLAIN_COPY_INLINE_PROPERTIES]>>
    {
        let data = self.object_data(source)?;
        let excluded = excluded
            .iter()
            .map(|key| {
                self.heap
                    .string(*key)
                    .and_then(|text| self.lookup_atom(text.host_string()))
            })
            .collect::<smallvec::SmallVec<[Option<Atom>; PLAIN_COPY_INLINE_PROPERTIES]>>();
        let mut copies = smallvec::SmallVec::<
            [(Atom, Value, PlainCopyWrite); PLAIN_COPY_INLINE_PROPERTIES],
        >::new();
        // The target's record is one lookup for every key of the loop.
        let target_object = self.object_data(target);
        for (atom, slot) in slots.iter() {
            if excluded.contains(&Some(*atom)) {
                continue;
            }
            let slot = *slot as usize;
            if self
                .slot_attributes(data, slot)
                .is_none_or(|attributes| attributes.accessor)
            {
                return None;
            }
            let value = self.heap.property_get(data, slot)?;
            let write = self.plain_copy_write(target_object, shapes, kind, *atom)?;
            copies.push((*atom, value, write));
        }
        Some(copies)
    }

    /// How a plain copy writes `atom` into the target: over the own data property it has (its
    /// slot in `target_object`), or as an add. `None` where the write is not plain.
    fn plain_copy_write(
        &self,
        target_object: Option<&Object>,
        shapes: PlainCopyShapes,
        kind: PropertyCopyKind,
        atom: Atom,
    ) -> Option<PlainCopyWrite> {
        let key = PropertyKey::string(atom);
        match self.property_shape_slot(shapes.target_shape, key) {
            Some(slot) => {
                let attributes =
                    target_object.and_then(|object| self.slot_attributes(object, slot))?;
                // CreateDataProperty keeps a default data property's attributes; `Set` writes
                // any own writable data property.
                let writable = !attributes.accessor && attributes.writable;
                let keeps = kind == PropertyCopyKind::Set
                    || (attributes.enumerable && attributes.configurable);
                if !writable || !keeps || self.method_caches_may_name(atom) {
                    return None;
                }
                Some(PlainCopyWrite::Slot(slot))
            }
            None => {
                if kind == PropertyCopyKind::Set
                    && self.chain_intercepts_set(shapes.target_proto, key)
                {
                    return None;
                }
                Some(PlainCopyWrite::Add)
            }
        }
    }

    /// Writes one entry of a plain copy into `target`: over its slot, or as a data add.
    fn write_plain_copy(&mut self, target: Value, atom: Atom, value: Value, write: PlainCopyWrite) {
        match write {
            PlainCopyWrite::Slot(slot) => self.heap.property_set(target, slot, value),
            PlainCopyWrite::Add => {
                if self
                    .create_shape_data_property(
                        target,
                        PropertyKey::string(atom),
                        value,
                        DEFAULT_DATA_ATTRIBUTES,
                    )
                    .is_err()
                {
                    unreachable!("an extensible ordinary target accepts a new data property");
                }
            }
        }
    }

    /// Records the shape a plain copy reached, for the next copy of the same source shape, in
    /// `plain_copy_shapes`, and for a `Set` also in `plain_assign_shapes` under the chain's cell.
    fn record_plain_copy_memo(
        &mut self,
        shapes: PlainCopyShapes,
        kind: PropertyCopyKind,
        shape: u32,
        slots: &EnumerableSlots,
    ) {
        self.plain_copy_shapes
            .record(shapes.target_shape, shapes.source_shape, shape);
        // The target is no prototype, so its adds changed no layout of the chain the copy
        // walked, which holds under the cell made now (each link marked a prototype first).
        if kind == PropertyCopyKind::Set
            && let Some(cell) = self.chain_cell_to_end(shapes.target_proto)
        {
            let words = self.plain_copy_words_epoch(shapes.source_shape, shape, slots);
            let entry = super::super::shape_memo::PlainAssignShape { shape, cell, words };
            self.plain_assign_shapes.record(
                shapes.target_shape,
                (shapes.source_shape, shapes.target_proto),
                entry,
            );
        }
    }

    /// Records, after `Object.assign` adopted `source`'s shape onto the empty `target` (`before`
    /// is the target's shape, prototype and prototype flag first), the memo the next copy of that
    /// source shape takes (`copy_into_fresh_empty`) rather than walking the chain for each key again:
    /// the adoption proved the chain's keys plain, which holds under the cell made now.
    fn memoize_adopted_set_copy(
        &mut self,
        target: Value,
        source: Value,
        before: Option<(u32, Value, bool)>,
    ) {
        if let Some((target_shape, target_proto, false)) = before
            && let Some(shape) = self.object_data(target).map(Object::shape)
            && let Some(slots) = self.shape_enumerable_slots(source)
            && let Some(cell) = self.chain_cell_to_end(target_proto)
        {
            let words = self.plain_copy_words_epoch(shape, shape, &slots);
            let entry = super::super::shape_memo::PlainAssignShape { shape, cell, words };
            self.plain_assign_shapes
                .record(target_shape, (shape, target_proto), entry);
        }
    }

    /// Gives an empty `target` the properties `values` of `atoms` under `shape`, the shape their
    /// adds in order reach (`plain_copy_shapes`).
    pub(in crate::vm) fn initialize_plain_copy(
        &mut self,
        target: Value,
        shape: u32,
        values: &[Value],
        atoms: impl Iterator<Item = Atom>,
    ) {
        self.heap
            .initialize_object_properties(target, shape, values);
        self.note_plain_copy_atoms(target, atoms);
    }

    /// Invalidates the method caches that a plain copy's adds of `atoms` to `target` may name.
    pub(in crate::vm) fn note_plain_copy_atoms(
        &mut self,
        target: Value,
        atoms: impl Iterator<Item = Atom>,
    ) {
        for atom in atoms {
            if self.method_caches_may_name(atom) {
                self.invalidate_method_caches_for_prototype_add(target, atom);
            }
        }
    }

    /// The owner epoch under which the source's `slots`, a shape's whole storage in order, encode as
    /// the words of `shape` (`Heap::slot_encodings_match`); `None` where the slots are not contiguous
    /// or some slot's encoding differs.
    pub(super) fn plain_copy_words_epoch(
        &self,
        source_shape: u32,
        shape: u32,
        slots: &EnumerableSlots,
    ) -> Option<u64> {
        (slots.contiguous()
            && self
                .heap
                .slot_encodings_match(source_shape, shape, slots.len()))
        .then(|| self.heap.slot_encoding_epoch())
    }

    /// Reads the values of `slots` of `data` into `values`, one per slot in order (`values` holds
    /// as many as `slots`). `slots` came from `shape_enumerable_slots`, so `data` is a shaped
    /// object outside dictionary storage whose listed slots all exist and none is deleted; a
    /// contiguous `slots` reads the storage's first values in order. `false` for a read the
    /// storage declines, before any value is used.
    pub(in crate::vm) fn read_shaped_values(
        &self,
        data: &Object,
        slots: &EnumerableSlots,
        values: &mut [Value],
    ) -> bool {
        values.iter_mut().enumerate().all(|(index, value)| {
            let slot = if slots.contiguous() {
                index
            } else {
                slots[index].1 as usize
            };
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
