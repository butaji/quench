//! Object spread of a plain source into an empty literal: the target adopts the source's shape.
use super::object_symbols::PLAIN_COPY_INLINE_PROPERTIES;
use super::property_key::PropertyKey;
use super::shape_memo::{CopySite, PlainAssignShape};
use super::enumerable_key_memo::EnumerableSlots;
use super::*;
use quench_edge::ShapeId;

impl Vm {
    /// `copy_plain_data_properties` for `{...source}` into an empty ordinary target. Holds when
    /// the target is an extensible ordinary object with no own property (a root shape, storage
    /// empty, not a prototype) and the source's prototype; the source is an ordinary object
    /// (not a Proxy, array, typed array, string wrapper, module namespace, arguments object,
    /// or dictionary) whose shape is a chain of default `Add` transitions from the root, every
    /// key a string key and every property a writable, enumerable, configurable data property,
    /// with no deletion or descriptor change. The target then takes the source's shape and
    /// slot values in one bulk write: adding those properties in order to an empty object
    /// reaches that same shape, and a shape carries only keys, slots and attributes. Excluded
    /// keys (a rest pattern) disqualify the copy. Runs no guest code and cannot throw; `false`,
    /// before any effect, leaves the copy to the general path.
    pub(super) fn adopt_source_shape(
        &mut self,
        target: Value,
        source: Value,
        exclusions: Value,
    ) -> bool {
        if self
            .heap
            .array_elements(exclusions)
            .is_some_and(|elements| !elements.is_empty(self.heap.element_arena()))
        {
            return false;
        }
        let Some((source_shape, target_shape)) = self.adoptable_shapes(target, source) else {
            return false;
        };
        self.adopt_by_slot_memo(target, source, source_shape, target_shape)
            || self.adopt_by_add_chain(target, source, source_shape, target_shape)
    }

    /// The copy of `adopt_source_shape` by walking the source's add chain from its leaf: every
    /// transition must be a default data add of a string key. `false` before any effect where the
    /// chain or the source's slots do not fit.
    fn adopt_by_add_chain(
        &mut self,
        target: Value,
        source: Value,
        source_shape: ShapeId,
        target_shape: ShapeId,
    ) -> bool {
        let Some(atoms) = self.add_chain_atoms(source_shape) else {
            return false;
        };
        if atoms.is_empty() {
            return true;
        }
        let Some(values) = self.source_slot_values(source, atoms.len()) else {
            return false;
        };
        self.initialize_plain_copy(target, source_shape, &values);
        self.shape
            .plain_copy
            .record(target_shape, source_shape, source_shape);
        true
    }

    /// The shapes of `source` and `target` when the copy of `adopt_source_shape` can hold between
    /// them: both list their enumerable keys, the source is an ordinary, non-dictionary object of
    /// ordinary kind, the target an extensible empty one, and both share their prototype.
    fn adoptable_shapes(&self, target: Value, source: Value) -> Option<(ShapeId, ShapeId)> {
        let (Some(source_data), Some(target_data)) =
            (self.object_data(source), self.object_data(target))
        else {
            return None;
        };
        if !self.adoptable_source(source, source_data)
            || !self.adoptable_target(target, target_data)
            || target_data.proto() != source_data.proto()
        {
            return None;
        }
        Some((source_data.shape(), target_data.shape()))
    }

    /// Whether `source`, whose record is `data`, is an ordinary object whose enumerable keys its
    /// shape lists, with no side descriptors and no dictionary shape.
    fn adoptable_source(&self, source: Value, data: &Object) -> bool {
        self.shape_lists_enumerable_keys(source)
            && !data.is_arguments_object(self.heap.extras_arena())
            && !data.has_side_descriptors(self.heap.extras_arena())
            && !self.shape_is_dictionary(data.shape())
    }

    /// Whether `target`, whose record is `data`, is an extensible, empty ordinary object: a root
    /// shape with no side descriptors, never a prototype, and no dictionary shape.
    fn adoptable_target(&self, target: Value, data: &Object) -> bool {
        self.shape_lists_enumerable_keys(target)
            && data.is_extensible(self.heap.extras_arena())
            && !data.is_arguments_object(self.heap.extras_arena())
            && !data.is_module_namespace(self.heap.extras_arena())
            && !data.has_side_descriptors(self.heap.extras_arena())
            && !self.heap.object_was_used_as_prototype(target)
            && !self.shape_is_dictionary(data.shape())
            && self.shapes[data.shape().index()].parent().is_none()
    }

    /// The values of the first `count` slots of the ordinary object `source`, `None` where one of them
    /// is absent.
    fn source_slot_values(
        &self,
        source: Value,
        count: usize,
    ) -> Option<smallvec::SmallVec<[Value; PLAIN_COPY_INLINE_PROPERTIES]>> {
        let source_data = self.object_data(source)?;
        let mut values = smallvec::SmallVec::<[Value; PLAIN_COPY_INLINE_PROPERTIES]>::new();
        for slot in 0..count {
            values.push(self.heap.property_get(source_data, slot)?);
        }
        Some(values)
    }

    /// The copy of `adopt_source_shape` by the slot memo of an earlier spread into this root: a
    /// source shape an earlier spread adopted (`plain_copy_shapes` naming the source shape itself) is
    /// a chain of default adds, which no later change makes otherwise, so its values are copied by
    /// its slot memo without walking the chain again. `false` where the memo does not apply.
    fn adopt_by_slot_memo(
        &mut self,
        target: Value,
        source: Value,
        source_shape: ShapeId,
        target_shape: ShapeId,
    ) -> bool {
        if self.shape.plain_copy.get(target_shape, source_shape) != Some(source_shape) {
            return false;
        }
        let Some(slots) = self.shape.enumerable_keys.get(source_shape) else {
            return false;
        };
        if slots.is_empty() {
            return true;
        }
        let Some(source_data) = self.object_data(source) else {
            return false;
        };
        let mut values = smallvec::SmallVec::<[Value; PLAIN_COPY_INLINE_PROPERTIES]>::from_elem(
            Value::UNDEFINED,
            slots.len(),
        );
        if !self.read_shaped_values(source_data, &slots, &mut values) {
            return false;
        }
        self.initialize_plain_copy(target, source_shape, &values);
        true
    }

    /// The keys of the default string-keyed add chain `source_shape` is, in slot order, when its
    /// storage holds exactly those slots. `None` for any other shape.
    fn add_chain_atoms(
        &self,
        source_shape: ShapeId,
    ) -> Option<smallvec::SmallVec<[Atom; PLAIN_COPY_INLINE_PROPERTIES]>> {
        let mut atoms = smallvec::SmallVec::<[Atom; PLAIN_COPY_INLINE_PROPERTIES]>::new();
        let mut current = source_shape;
        while let Some(parent) = self.shapes[current.index()].parent() {
            match self.shapes[current.index()].transition {
                ShapeTransition::Add {
                    key: PropertyKey::String(atom),
                    attributes,
                    ..
                } if attributes == AddAttributes::data(DEFAULT_DATA_ATTRIBUTES) => atoms.push(atom),
                _ => return None,
            }
            current = parent;
        }
        // Adds take slots in order from the root, so after the reversal the i-th key owns slot i.
        if self.shapes[source_shape.index()].storage_len() != atoms.len() {
            return None;
        }
        atoms.reverse();
        Some(atoms)
    }

    /// `adopt_source_shape` for `Object.assign`, whose copies are `[[Set]]`s rather than
    /// CreateDataProperty. A set of a source key on the target creates the same own data property
    /// as CreateDataProperty when no object on the target's prototype chain has that key as an
    /// accessor (a setter would run) or as a read-only data property (the write would be refused).
    /// So the target takes the source's shape only when every key of the source's shape passes
    /// that check, and `adopt_source_shape` holds. The check walks the chain from the target's
    /// prototype and stops at the first object that holds the key, as `OrdinarySet` does; a Proxy,
    /// an exotic or frozen object on the chain, and the key `__proto__` (Object.prototype's
    /// accessor) answer `false`. Runs no guest code and cannot throw; `false`, before any effect,
    /// leaves the copy to the general path.
    ///
    /// A passed check is recorded in `plain_assign_shapes` under the target's shape, the source's
    /// shape and the target's prototype, held on the chain's layouts; while that entry stands, the
    /// chain still intercepts none of the keys, and a hit skips the walk.
    pub(crate) fn adopt_source_shape_for_set(&mut self, target: Value, source: Value) -> bool {
        let (Some(source_data), Some(target_data)) =
            (self.object_data(source), self.object_data(target))
        else {
            return false;
        };
        let site = CopySite {
            target: target_data.shape(),
            source: source_data.shape(),
            prototype: target_data.proto(),
        };
        let previous = self.shape.plain_assign.get(site);
        let Some(slots) = self.shape_enumerable_slots(source) else {
            return false;
        };
        if previous.is_none() && !self.set_copies_clear_of_chain(site.prototype, &slots) {
            return false;
        }
        if !self.adopt_source_shape(target, source, Value::UNDEFINED) {
            return false;
        }
        self.record_set_copy_proof(site, previous, &slots);
        true
    }

    /// Records the proof that a set copy of `slots` may adopt the shape at `site`, unless
    /// `previous` already holds it. An empty copy leaves the target's root untouched, so its proof
    /// names the target's shape; every other adoption installs the source shape.
    fn record_set_copy_proof(
        &mut self,
        site: CopySite,
        previous: Option<PlainAssignShape>,
        slots: &EnumerableSlots,
    ) {
        let shape = if slots.is_empty() { site.target } else { site.source };
        if previous.is_none_or(|entry| {
            entry.shape != shape || entry.words != Some(self.heap.slot_encoding_epoch())
        }) {
            self.record_assign_shape_proof(site, shape, slots);
        }
    }

    /// Check each enumerable key for an interception by the target's prototype chain.
    fn set_copies_clear_of_chain(&self, prototype: Value, slots: &EnumerableSlots) -> bool {
        for &(atom, _) in slots.iter() {
            if self.atom_units_equal_str(atom, "__proto__") {
                return false;
            }
            let mut holder = prototype;
            while !holder.is_null() {
                let Some(data) = self.object_data(holder) else {
                    return false;
                };
                if !self.shape_lists_enumerable_keys(holder)
                    || data.is_arguments_object(self.heap.extras_arena())
                    || data.is_frozen(self.heap.extras_arena())
                {
                    return false;
                }
                if let Some(attributes) =
                    self.property_attributes(holder, PropertyKey::string(atom))
                {
                    if attributes.accessor || !attributes.writable {
                        return false;
                    }
                    break;
                }
                holder = data.proto();
            }
        }
        true
    }
}
