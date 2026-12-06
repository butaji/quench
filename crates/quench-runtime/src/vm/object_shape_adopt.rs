//! Object spread of a plain source into an empty literal: the target adopts the source's shape.
use super::property_key::PropertyKey;
use super::*;

/// Properties an adopted shape gathers without allocating.
const ADOPT_INLINE_PROPERTIES: usize = 16;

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
            .is_some_and(|elements| !elements.is_empty())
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
        source_shape: u32,
        target_shape: u32,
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
        self.initialize_plain_copy(target, source_shape, &values, atoms.iter().copied());
        self.shape_state
            .plain_copy_shapes
            .record(target_shape, source_shape, source_shape);
        true
    }

    /// The shapes of `source` and `target` when the copy of `adopt_source_shape` can hold between
    /// them: both list their enumerable keys, the source is an ordinary, non-dictionary object of
    /// ordinary kind, the target an extensible empty one, and both share their prototype.
    fn adoptable_shapes(&self, target: Value, source: Value) -> Option<(u32, u32)> {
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
            && !data.is_arguments_object()
            && !data.has_side_descriptors()
            && !self.shape_is_dictionary(data.shape())
    }

    /// Whether `target`, whose record is `data`, is an extensible, empty ordinary object: a root
    /// shape with no side descriptors, never a prototype, and no dictionary shape.
    fn adoptable_target(&self, target: Value, data: &Object) -> bool {
        self.shape_lists_enumerable_keys(target)
            && data.is_extensible()
            && !data.is_arguments_object()
            && !data.is_module_namespace()
            && !data.has_side_descriptors()
            && !data.was_used_as_prototype()
            && !self.shape_is_dictionary(data.shape())
            && self.shape_state.shapes[data.shape() as usize]
                .parent()
                .is_none()
    }

    /// The values of the first `count` slots of the ordinary object `source`, `None` where one of them
    /// is absent.
    fn source_slot_values(
        &self,
        source: Value,
        count: usize,
    ) -> Option<smallvec::SmallVec<[Value; ADOPT_INLINE_PROPERTIES]>> {
        let source_data = self.object_data(source)?;
        let mut values = smallvec::SmallVec::<[Value; ADOPT_INLINE_PROPERTIES]>::new();
        for slot in 0..count {
            values.push(self.core.heap.property_get(source_data, slot)?);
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
        source_shape: u32,
        target_shape: u32,
    ) -> bool {
        if self
            .shape_state
            .plain_copy_shapes
            .get(target_shape, source_shape)
            != Some(source_shape)
        {
            return false;
        }
        let Some(slots) = self.object_tables.enumerable_keys.get(source_shape) else {
            return false;
        };
        if slots.len() == 0 {
            return true;
        }
        let Some(source_data) = self.object_data(source) else {
            return false;
        };
        let mut values = smallvec::SmallVec::<[Value; ADOPT_INLINE_PROPERTIES]>::from_elem(
            Value::UNDEFINED,
            slots.len(),
        );
        if !self.read_shaped_values(source_data, &slots, &mut values) {
            return false;
        }
        self.initialize_plain_copy(
            target,
            source_shape,
            &values,
            slots.iter().map(|(atom, _)| *atom),
        );
        true
    }

    /// The keys of the default string-keyed add chain `source_shape` is, in slot order, when its
    /// storage holds exactly those slots. `None` for any other shape.
    fn add_chain_atoms(
        &self,
        source_shape: u32,
    ) -> Option<smallvec::SmallVec<[Atom; ADOPT_INLINE_PROPERTIES]>> {
        let mut atoms = smallvec::SmallVec::<[Atom; ADOPT_INLINE_PROPERTIES]>::new();
        let mut current = source_shape;
        while let Some(parent) = self.shape_state.shapes[current as usize].parent() {
            match self.shape_state.shapes[current as usize].transition {
                ShapeTransition::Add {
                    key: PropertyKey::String(atom),
                    attributes,
                    ..
                } if attributes == DEFAULT_DATA_ATTRIBUTES => atoms.push(atom),
                _ => return None,
            }
            current = parent;
        }
        // Adds take slots in order from the root, so after the reversal the i-th key owns slot i.
        if self.shape_state.shapes[source_shape as usize].storage_len() != atoms.len() {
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
    /// shape and the target's prototype, with the chain's cell (`heap::ChainCell`); while that cell
    /// holds, the chain still intercepts none of the keys, and a hit skips the walk.
    pub(crate) fn adopt_source_shape_for_set(&mut self, target: Value, source: Value) -> bool {
        let (Some(source_data), Some(target_data)) =
            (self.object_data(source), self.object_data(target))
        else {
            return false;
        };
        let target_proto = target_data.proto();
        let target_shape = target_data.shape();
        let source_shape = source_data.shape();
        if self.assign_shape_proved(target_shape, source_shape, target_proto) {
            return self.adopt_source_shape(target, source, Value::UNDEFINED);
        }
        if !self.set_copies_clear_of_chain(target_proto, source)
            || !self.adopt_source_shape(target, source, Value::UNDEFINED)
        {
            return false;
        }
        self.record_assign_shape_proof(target_shape, source_shape, target_proto);
        true
    }

    /// Records the proof of `adopt_source_shape_for_set` for a receiver of `target_shape` under
    /// `target_proto`, with the chain's cell, once the copy has taken effect, so a refused copy
    /// records nothing. The target is no prototype, so its adds changed no layout of the chain the
    /// walk read.
    fn record_assign_shape_proof(
        &mut self,
        target_shape: u32,
        source_shape: u32,
        target_proto: Value,
    ) {
        if let Some(cell) = self.chain_cell_to_end(target_proto) {
            let entry = super::shape_memo::PlainAssignShape {
                shape: source_shape,
                cell,
                words: None,
            };
            self.shape_state.plain_assign_shapes.record(
                target_shape,
                (source_shape, target_proto),
                entry,
            );
        }
    }

    /// Whether the chain of `target_proto` is still proved clear of the keys of `source_shape` for a
    /// receiver of `target_shape` (`plain_assign_shapes`): its recorded cell still holds.
    fn assign_shape_proved(
        &self,
        target_shape: u32,
        source_shape: u32,
        target_proto: Value,
    ) -> bool {
        self.shape_state
            .plain_assign_shapes
            .get(target_shape, (source_shape, target_proto))
            .is_some_and(|entry| entry.cell.holds())
    }

    /// Whether `shape` is a chain of default data adds of string keys from the root, so the i-th
    /// key owns slot i and the shape has no other slot. A fact of the shape alone.
    fn plain_add_chain(&self, shape: u32) -> bool {
        let mut adds = 0usize;
        let mut current = shape;
        while let Some(parent) = self.shape_state.shapes[current as usize].parent() {
            match self.shape_state.shapes[current as usize].transition {
                ShapeTransition::Add {
                    key: PropertyKey::String(_),
                    attributes,
                    ..
                } if attributes == DEFAULT_DATA_ATTRIBUTES => adds += 1,
                _ => return false,
            }
            current = parent;
        }
        self.shape_state.shapes[shape as usize].storage_len() == adds
    }

    /// Whether no key of `source`'s shape meets `__proto__`, or an accessor or a read-only data
    /// property on the chain from `prototype`: the walk of `adopt_source_shape_for_set`. Reads
    /// only. `false` where a link is a Proxy, exotic or frozen object, or the source's keys are
    /// not its shape's enumerable slots.
    fn set_copies_clear_of_chain(&self, prototype: Value, source: Value) -> bool {
        let Some(slots) = self.shape_enumerable_slots(source) else {
            return false;
        };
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
                    || data.is_arguments_object()
                    || data.is_frozen()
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
