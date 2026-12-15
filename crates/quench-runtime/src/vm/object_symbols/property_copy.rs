//! Object symbol-keyed property: property copy.

use quench_rows::SlotIndex;

use super::*;
use crate::api::DescriptorFields;
use quench_edge::ShapeId;
use crate::staged::Strict;

#[path = "property_copy/memo.rs"]
mod memo;

/// The shapes a plain copy reads off its target and source before it writes: the target's
/// shape and prototype, the source's shape, and whether the copy memoizes (an empty target and
/// no excluded key).
#[derive(Clone, Copy)]
struct PlainCopyShapes {
    target_shape: ShapeId,
    target_proto: Value,
    source_shape: ShapeId,
    memoizes: bool,
}

/// The writes of one plain copy, each with the value it reads, in source order.
type PlainCopies =
    smallvec::SmallVec<[(Atom, Value, PlainCopyWrite); PLAIN_COPY_INLINE_PROPERTIES]>;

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
            .map_or_else(Vec::new, |elements| elements.to_vec(self.heap.element_arena()));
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
        if source.is_null() || source.is_undefined() {
            return true;
        }
        // A source's index keys are in its indexed store, which the shape copy does not read.
        if self.holds_index_keys(source) {
            return false;
        }
        if self.adopt_source_shape(target, source, exclusions) {
            return true;
        }
        let excluded =
            self.heap
                .array_elements(exclusions)
                .map_or_else(smallvec::SmallVec::new, |elements| {
                    elements
                        .iter(self.heap.element_arena())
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
            PropertyCopyKind::Set => self.set_index_mode::<Strict>(p, target, key, value)?,
            PropertyCopyKind::CreateDataProperty => self.define_property_or_throw(
                p,
                target,
                key,
                DescriptorFields::<Value>::data(value),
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
        if self.holds_index_keys(source) {
            return false;
        }
        if self.adopt_source_shape_of_copy(target, source, excluded, kind) {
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

    /// `Object.assign` onto an empty target takes the source's shape when no key could meet
    /// `__proto__`, an accessor or a read-only property on the target's chain; the adoption
    /// memoizes the copy (`memoize_adopted_set_copy`).
    fn adopt_source_shape_of_copy(
        &mut self,
        target: Value,
        source: Value,
        excluded: &[Value],
        kind: PropertyCopyKind,
    ) -> bool {
        let before = self
            .heap
            .object_record(target)
            .map(|data| (data.shape(), data.proto(), self.heap.object_was_used_as_prototype(target)));
        let adopts = matches!(kind, PropertyCopyKind::Set)
            && excluded.is_empty()
            && self.adopt_source_shape_for_set(target, source);
        if adopts {
            self.memoize_adopted_set_copy(target, source, before);
        }
        adopts
    }

    /// The shapes of a plain copy of a source of `source_shape` into `target_data`. The copy
    /// memoizes when the target is empty and no key is excluded: an empty target reaching the
    /// shape its first copy of such a source reached takes its storage at once (`plain_copy_shapes`),
    /// because that copy proved the source shape's enumerable properties data properties, none
    /// symbol-keyed, and a spread needs no more of an empty target.
    fn plain_copy_shapes_of(
        &self,
        target_data: &Object,
        source_shape: ShapeId,
        excluded: &[Value],
    ) -> PlainCopyShapes {
        let target_shape = target_data.shape();
        PlainCopyShapes {
            target_shape,
            target_proto: target_data.proto(),
            source_shape,
            memoizes: excluded.is_empty()
                && self.shapes[target_shape.index()].storage_len() == 0
                && !target_data.was_used_as_prototype(self.heap.extras_arena()),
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
                .shape
                .plain_copy
                .get(shapes.target_shape, shapes.source_shape)
        {
            self.initialize_recorded_copy(target, shape, &copies);
            return true;
        }
        for (atom, value, write) in copies {
            self.write_plain_copy(target, atom, value, write);
        }
        self.record_plain_copy_memo(target, shapes, kind, slots);
        true
    }

    /// Whether a plain copy may add to `target_data`: an extensible ordinary record of a
    /// non-dictionary shape, not an arguments object, module namespace or one with side
    /// descriptors.
    fn plain_copy_accepts_target(&self, target_data: &Object) -> bool {
        target_data.is_extensible(self.heap.extras_arena())
            && !target_data.is_arguments_object(self.heap.extras_arena())
            && !target_data.is_module_namespace(self.heap.extras_arena())
            && !target_data.has_side_descriptors(self.heap.extras_arena())
            && !self.shape_is_dictionary(target_data.shape())
    }

    /// The shape a plain copy of this source shape into this target shape reached before, from
    /// `plain_copy_shapes` for an add, or from `plain_assign_shapes` for a `Set` whose chain holds.
    fn plain_copy_memoized_shape(
        &self,
        kind: PropertyCopyKind,
        shapes: PlainCopyShapes,
    ) -> Option<ShapeId> {
        match kind {
            PropertyCopyKind::CreateDataProperty => self
                .shape
                .plain_copy
                .get(shapes.target_shape, shapes.source_shape),
            PropertyCopyKind::Set => self
                .shape
                .plain_assign
                .get(
                    shapes.target_shape,
                    (shapes.source_shape, shapes.target_proto),
                )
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
        shape: ShapeId,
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
        self.initialize_plain_copy(target, shape, &values);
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
    ) -> Option<PlainCopies> {
        let data = self.object_data(source)?;
        let excluded = self.excluded_plain_atoms(excluded);
        let mut copies = PlainCopies::new();
        // The target's record is one lookup for every key of the loop.
        let target_object = self.object_data(target);
        for (atom, slot) in slots.iter() {
            if excluded.contains(&Some(*atom)) {
                continue;
            }
            let slot = SlotIndex::from_word(*slot);
            if self
                .slot_attributes(data, slot)
                .is_none_or(|attributes| attributes.accessor)
            {
                return None;
            }
            let value = self.heap.property_get(data, slot.index())?;
            let write = self.plain_copy_write(target_object, shapes, kind, *atom)?;
            copies.push((*atom, value, write));
        }
        Some(copies)
    }

    /// The atoms of the keys a plain copy excludes; `None` for a key that has no atom.
    fn excluded_plain_atoms(
        &self,
        excluded: &[Value],
    ) -> smallvec::SmallVec<[Option<Atom>; PLAIN_COPY_INLINE_PROPERTIES]> {
        excluded
            .iter()
            .map(|key| {
                self.heap
                    .string(*key)
                    .and_then(|text| self.lookup_atom(text.host_string()))
            })
            .collect()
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
                if !writable || !keeps {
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
            PlainCopyWrite::Slot(slot) => self.heap.property_set(target, slot.index(), value),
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
