use super::property_key::PropertyKey;
use super::*;
use crate::api::DescriptorFields;

mod arguments;
mod array_length;

/// Cost of probing one array index (format, atom lookup, descriptor lookup) relative to examining
/// one descriptor-table entry.
const INDEX_PROBE_COST_RATIO: usize = 8;

pub(super) const ARRAY_LENGTH_ATTRIBUTES: PropertyAttributes = PropertyAttributes {
    enumerable: false,
    configurable: false,
    ..DEFAULT_PROPERTY_ATTRIBUTES
};

impl Vm {
    /// An own array's `length`: inline for a direct array without extras, whose dense
    /// elements' count is its length (no arguments object, no sparse elements:
    /// `Object::mark_sparse_elements`), as `emit_array_length_read` reads it; any other
    /// target out of line.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn own_array_length(&self, target: Value) -> Option<usize> {
        // An array with extras (named properties) has its elements' length too, unless it
        // ever held sparse elements, whose length the side table keeps.
        if let Some(object) = self.heap.record_array(target)
            && !object.is_one_based(&self.heap.extras_arena, &self.heap.element_arena)
            && (!object.has_extras()
                || (!object.has_sparse_elements(&self.heap.extras_arena) && !object.is_arguments_object(&self.heap.extras_arena)))
        {
            return Some(object.element_len(&self.heap.extras_arena, &self.heap.element_arena));
        }
        self.own_array_length_general(target)
    }

    #[inline(never)]
    fn own_array_length_general(&self, target: Value) -> Option<usize> {
        // A direct array's record is found inline, as nearly every `length` read finds it.
        let object = match self.heap.record_array(target) {
            Some(object) => object,
            None => self.heap.array(target)?,
        };
        let dense_len = object.element_len(&self.heap.extras_arena, &self.heap.element_arena);
        (!object.is_arguments_object(&self.heap.extras_arena) && !object.is_one_based(&self.heap.extras_arena, &self.heap.element_arena)).then(|| {
            self.heap
                .sparse_length(target)
                .unwrap_or(0)
                .max(dense_len)
        })
    }

    /// `shift` of a non-empty array of `length` whose every index is an ordinary own data
    /// element or an unobserved hole (`holes_unobserved`), and whose `length` is writable,
    /// so shifting runs no guest code: one vector removal, which moves holes as the ordered
    /// algorithm's deletes do. Anything else leaves `None`, for that algorithm.
    pub(super) fn shift_dense(&mut self, object: Value, length: usize) -> Option<Value> {
        let writable_length = self
            .property_attributes(
                object,
                super::property_key::PropertyKey::string(self.atom.length),
            )
            .is_some_and(|attributes| attributes.writable);
        if !self.is_dense_shift_target(object, length) || !writable_length {
            return None;
        }
        let first = self
            .heap
            .array_mutation(object)
            .expect("dense array guard")
            .remove_element(0);
        Some(if first.is_deleted() {
            Value::UNDEFINED
        } else {
            first
        })
    }

    /// Whether `object`, of `length` elements, is an extensible plain array whose elements are all dense
    /// ordinary data or unobserved holes, so that `shift_dense` may remove the first element directly.
    fn is_dense_shift_target(&self, object: Value, length: usize) -> bool {
        length > 0
            && self.heap.sparse_length(object).is_none()
            && self.heap.array(object).is_some_and(|data| {
                data.is_extensible(&self.heap.extras_arena)
                    && !data.is_arguments_object(&self.heap.extras_arena)
                    && !data.has_indexed_descriptors(&self.heap.extras_arena)
                    && data
                        .elements_if_backed(&self.heap.extras_arena)
                        .is_some_and(|elements| {
                            elements.len(&self.heap.element_arena) == length
                                && self.holes_unobserved(object, &elements.values_cow(&self.heap.element_arena))
                        })
            })
    }

    /// Whether no prototype could fill a hole of `values`, the elements of `object`, or they
    /// hold none: the chain's proof answers in O(1) before the scan.
    pub(super) fn holes_unobserved(&self, object: Value, values: &[Value]) -> bool {
        self.prototypes_hold_no_index(object) || !values.iter().any(|value| value.is_deleted())
    }

    /// `shift` of an array as `shift_dense` makes it, which observes nothing.
    pub fn plain_array_shift(&mut self, this: Value) -> Option<Value> {
        let length = self.own_array_length(this)?;
        self.shift_dense(this, length)
    }

    /// The length of a string primitive, in UTF-16 code units: its own `length`, which no
    /// prototype can shadow.
    pub fn string_length(&self, value: Value) -> Option<usize> {
        crate::staged::string_length::concrete_string_length(&self.heap, value)
    }

    /// Whether the object `target` has an own element or indexed descriptor at `index`.
    pub(super) fn has_own_array_index(&self, target: Value, index: usize) -> bool {
        self.array_descriptor(target, index).is_some() || self.own_element_present(target, index)
    }

    /// Whether `holder` stores an element at `index`, densely or sparsely.
    pub(super) fn own_element_present(&self, holder: Value, index: usize) -> bool {
        self.heap.indexed_present_element(holder, index).is_some()
            || self
                .heap
                .sparse_get(holder, index)
                .is_some_and(|value| !value.is_deleted())
    }

    pub(super) fn set_array_length(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        self.define_array_length(p, target, DescriptorFields::<Value>::value(value))
    }

    /// Descriptor entries of `target` at indices from `from` up to `length`. A short tail is probed
    /// index by index; a long one scans the VM-wide descriptor table instead, which costs about
    /// `INDEX_PROBE_COST_RATIO` times less per examined entry.
    fn array_descriptors_from(
        &self,
        target: Value,
        from: usize,
        length: usize,
    ) -> Vec<(Atom, usize, PropertyAttributes)> {
        if length.saturating_sub(from) <= self.descriptors.len() / INDEX_PROBE_COST_RATIO {
            return (from..length)
                .filter_map(|index| {
                    let (atom, attributes) = self.array_descriptor_entry(target, index)?;
                    Some((atom, index, attributes))
                })
                .collect();
        }
        self.descriptors
            .iter()
            .filter_map(|((object, key), attributes)| {
                let PropertyKey::String(atom) = *key else {
                    return None;
                };
                if *object != target || atom == self.atom.length {
                    return None;
                }
                let index = super::object_static::array_index(self.atom_name(atom))? as usize;
                (index >= from).then_some((atom, index, *attributes))
            })
            .collect()
    }

    /// The indices `target` holds as own properties, in ascending order: its present dense and
    /// sparse elements, and the indices that only an indexed descriptor names.
    pub(super) fn array_present_indices(&self, target: Value) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .dense_present_indices(target)
            .chain(self.sparse_present_indices(target))
            .collect();
        indices.extend(self.described_indices(target));
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    /// The present dense elements of `target`, by index, in slot order (one-based arrays counted from 1).
    fn dense_present_indices(&self, target: Value) -> impl Iterator<Item = usize> + '_ {
        self.heap.object(target).into_iter().flat_map(move |data| {
            let is_array = data.is_array();
            let origin = usize::from(is_array && data.is_one_based_array(self.heap.extras_arena(), self.heap.element_arena()));
            let len = data.element_len_where(is_array, self.heap.extras_arena(), self.heap.element_arena());
            (0..len).filter_map(move |slot| {
                data.element_at_where(is_array, slot, self.heap.extras_arena(), self.heap.element_arena())
                    .is_some_and(|value| !value.is_deleted())
                    .then_some(slot + origin)
            })
        })
    }

    /// The present sparse elements of `target`, by index.
    fn sparse_present_indices(&self, target: Value) -> impl Iterator<Item = usize> + '_ {
        self.heap
            .object(target)
            .and_then(|object| object.sparse(self.heap.extras_arena()))
            .into_iter()
            .flat_map(|sparse| {
                sparse
                    .values
                    .iter()
                    .filter(|(_, value)| !value.is_deleted())
                    .map(|(index, _)| *index)
            })
    }

    /// The indices that the descriptor table gives `target` an attribute entry at, none of
    /// which needs an element. An object without indexed descriptors has none.
    fn described_indices(&self, target: Value) -> Vec<usize> {
        if !self
            .object_data(target)
            .is_some_and(|object| object.has_indexed_descriptors(self.heap.extras_arena()))
        {
            return Vec::new();
        }
        self.descriptors
            .keys()
            .filter(|(object, _)| *object == target)
            .filter_map(|(_, key)| {
                let PropertyKey::String(atom) = *key else {
                    return None;
                };
                super::object_static::array_index(self.atom_name(atom)).map(|index| index as usize)
            })
            .collect()
    }

    pub(super) fn array_descriptor(
        &self,
        target: Value,
        index: usize,
    ) -> Option<PropertyAttributes> {
        self.array_descriptor_entry(target, index)
            .map(|(_, attributes)| attributes)
    }

    pub(super) fn array_descriptor_entry(
        &self,
        target: Value,
        index: usize,
    ) -> Option<(Atom, PropertyAttributes)> {
        // `insert_descriptor` marks every object it records an index-keyed entry for.
        if !self
            .object_data(target)
            .is_some_and(|object| object.has_indexed_descriptors(self.heap.extras_arena()))
        {
            return None;
        }
        let atom = self.lookup_array_index_atom(index)?;
        let attributes = self
            .descriptors
            .get(&(target, PropertyKey::string(atom)))
            .copied()?;
        Some((atom, attributes))
    }

    /// Finds an existing canonical index atom without allocating. An absent
    /// atom proves that no string-keyed property for this index can exist.
    #[quench_macros::test_visible]
    pub(super) fn lookup_array_index_atom(&self, index: usize) -> Option<Atom> {
        match u32::try_from(index) {
            Ok(index) if index < u32::MAX => self.atom.array_index.get(index),
            _ => self.lookup_atom(&index.to_string()),
        }
    }

    /// The property-key atom of array index `index`: the canonical index atom when one exists,
    /// otherwise interned from a stack-formatted decimal (no heap `String`).
    pub fn index_key_atom(&mut self, index: usize) -> Atom {
        if let Ok(small) = u32::try_from(index)
            && small < u32::MAX
            && let Some(atom) = self.atom.array_index.get(small)
        {
            return atom;
        }
        let mut buffer = itoa::Buffer::new();
        self.intern_atom(buffer.format(index))
    }

    pub(super) fn array_integrity_atoms(&mut self, target: Value) -> Vec<Atom> {
        let mut atoms = self
            .array_present_indices(target)
            .into_iter()
            .map(|index| self.index_key_atom(index))
            .collect::<Vec<_>>();
        if self.heap.array(target).is_some()
            && !self
                .object_data(target)
                .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            atoms.push(self.atom.length);
        }
        atoms
    }

    pub(super) fn array_is_integrity_level(&self, target: Value, freeze: bool) -> bool {
        if self
            .object_data(target)
            .is_some_and(|object| object.is_arguments_object(self.heap.extras_arena()))
        {
            return true;
        }
        // A real array's `length` is one more own property the level covers.
        let length_holds = self.heap.array(target).is_none() || {
            let length_attributes = self
                .property_attributes(target, PropertyKey::string(self.atom.length))
                .expect("array length has attributes");
            !length_attributes.configurable && (!freeze || !length_attributes.writable)
        };
        length_holds
            && self.array_present_indices(target).into_iter().all(|index| {
                let Some(atom) = self.lookup_array_index_atom(index) else {
                    return false;
                };
                let attributes = self
                    .descriptors
                    .get(&(target, PropertyKey::string(atom)))
                    .copied()
                    .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
                !attributes.configurable && (!freeze || !attributes.writable)
            })
    }

    /// The element of `target` at `index`, held in its elements or its sparse part, if present.
    fn array_existing_element(&self, target: Value, index: usize) -> Option<Value> {
        self.heap
            .indexed_present_element(target, index)
            .or_else(|| {
                self.heap
                    .sparse_get(target, index)
                    .filter(|value| !value.is_deleted())
            })
    }

    /// The attributes that `descriptor` gives the element `atom` of `target`, folded over its current
    /// ones (none for a new element), or `None` where the descriptor is not compatible with them.
    fn folded_array_property(
        &mut self,
        target: Value,
        atom: Atom,
        descriptor: &DescriptorFields<Value>,
        existing: Option<Value>,
        is_new: bool,
    ) -> Option<PropertyAttributes> {
        let current = self
            .descriptors
            .get(&(target, PropertyKey::string(atom)))
            .copied()
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        let attributes = descriptor.fold_attributes(current, is_new);
        let current_record = (!is_new).then(|| {
            DescriptorFields::<Value>::from_attributes(
                existing.unwrap_or(Value::UNDEFINED),
                current,
            )
        });
        let extensible = self.object_data(target).is_some_and(|object| object.is_extensible(self.heap.extras_arena()));
        if !descriptor.compatible_with(current_record, extensible, |a, b| self.same_value(a, b)) {
            return None;
        }
        Some(attributes)
    }

    /// Whether `index` lies past the length of `target` while its `length` is read-only, so that
    /// no new element can be added there.
    pub(in crate::vm) fn index_past_read_only_length(&self, target: Value, index: usize) -> bool {
        self.own_array_length(target).is_some_and(|length| index >= length)
            && self
                .property_attributes(target, PropertyKey::string(self.atom.length))
                .is_some_and(|attributes| !attributes.writable)
    }

    pub(super) fn define_array_property(
        &mut self,
        target: Value,
        index: usize,
        descriptor: DescriptorFields<Value>,
    ) -> Result<bool, JsError> {
        let atom = self.index_key_atom(index);
        let existing = self.array_existing_element(target, index);
        let is_new = existing.is_none()
            && !self
                .descriptors
                .contains_key(&(target, PropertyKey::string(atom)));
        if is_new && self.index_past_read_only_length(target, index) {
            return Ok(false);
        }
        let Some(attributes) =
            self.folded_array_property(target, atom, &descriptor, existing, is_new)
        else {
            return Ok(false);
        };
        let descriptor_value = descriptor.value;
        // A generic descriptor over an accessor keeps it an accessor, and accessors are holes.
        if attributes.accessor {
            self.unmap_argument_index(target, index);
            if !self.store_validated_array_element(target, index, Value::DELETED) {
                return Ok(false);
            }
            self.insert_descriptor(target, PropertyKey::string(atom), attributes);
            return Ok(true);
        }
        let next = descriptor_value.or(existing).unwrap_or(Value::UNDEFINED);
        if !self.store_validated_array_element(target, index, next) {
            return Ok(false);
        }
        self.insert_descriptor(target, PropertyKey::string(atom), attributes);
        if !attributes.writable {
            self.unmap_argument_index(target, index);
        }
        Ok(true)
    }

    pub(super) fn delete_array_index(&mut self, target: Value, index: usize) -> Value {
        let present = self.heap.indexed_present_element(target, index).is_some()
            || self.heap.sparse_get(target, index).is_some();
        let key = self.lookup_array_index_atom(index).map(PropertyKey::string);
        let has_descriptor = key.is_some_and(|key| self.descriptors.contains_key(&(target, key)));
        if !present && !has_descriptor {
            return Value::TRUE;
        }
        let attributes = key
            .and_then(|key| self.descriptors.get(&(target, key)).copied())
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        if !attributes.configurable {
            return Value::FALSE;
        }
        self.unmap_argument_index(target, index);
        if present {
            self.clear_present_array_index(target, index);
        }
        if let Some(key) = key {
            self.descriptors.remove(&(target, key));
        }
        Value::TRUE
    }

    fn clear_present_array_index(&mut self, target: Value, index: usize) {
        let slot = index - self.heap.object(target).map_or(0, |object| object.array_origin(self.heap.extras_arena(), self.heap.element_arena()));
        let dense = self
            .heap
            .indexed_element_len(target)
            .is_some_and(|len| slot < len);
        match self.heap.object_mutation(target) {
            Some(mut object) if dense => object.delete_dense_element(slot),
            _ => self.heap.sparse_set(target, index, Value::DELETED),
        }
    }
}
