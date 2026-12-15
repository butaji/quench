use super::array_view::{Match, Search};
use super::*;
use quench_edge::ShapeId;

mod fill_copy_and_delete;
mod push_and_append;
mod slice_concat_join;
mod species_lookup;
mod splice_and_shift;
mod tail_removal;
mod type_checks;
mod values;

/// An array shape `Vm::array_species_is_array_create` found without an own `constructor`, for
/// arrays of `prototype`, and the `constructor` that prototype held when proved. While the
/// `ArrayConstructor` fuse holds for `prototype` its slot still holds that constructor, so a
/// repeat check reads two fuse records and no slot. Shape compaction renumbers shapes and
/// clears it with the field caches.
pub(super) struct ArraySpeciesProof {
    shape: ShapeId,
    prototype: Value,
    /// The constructor `prototype` holds, with the dependent that clears the proof when a fuse breaks
    /// (`hold_fuse`); `None` while the proof only records the shape's lack of a constructor.
    constructor: Option<(Value, std::rc::Rc<crate::vm::cache_dependents::ClearOnRetire>)>,
}

impl PartialEq for ArraySpeciesProof {
    /// Two proofs are equal when they name the same shape, prototype and constructor dependent (by identity).
    fn eq(&self, other: &Self) -> bool {
        self.shape == other.shape
            && self.prototype == other.prototype
            && match (&self.constructor, &other.constructor) {
                (Some((value, dependent)), Some((other_value, other_dependent))) => {
                    value == other_value && std::rc::Rc::ptr_eq(dependent, other_dependent)
                }
                (None, None) => true,
                _ => false,
            }
    }
}

impl Eq for ArraySpeciesProof {}

impl Vm {
    /// The element `Array.prototype.at` reads for `value` among `length` elements: ToIntegerOrInfinity
    /// of `value`, then the staged relative position `element_at` (shared with
    /// `%TypedArray%.prototype.at`). `None` when the position lies outside the array.
    pub(super) fn indexed_at_index(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        length: usize,
    ) -> Result<Option<usize>, JsError> {
        let integer = crate::units::to_integer_or_infinity(self.to_number(p, value)?);
        Ok(crate::staged::typed_elements::element_at(integer, length))
    }

    #[quench_macros::test_visible]
    pub(super) fn array_value_at(&self, array: Value, index: usize) -> Value {
        values::ArrayValues::bind(&self.heap, array)
            .map_or(Value::UNDEFINED, |values| values.get(index))
    }

    /// `object`'s own data property `atom` (`Some(None)` when it has no own `atom`), read
    /// from its shape without a call; `None` for an accessor, or for an object keeping
    /// descriptors outside its shape, which its shape alone does not answer.
    pub fn own_plain_data(&self, object: Value, atom: Atom) -> Option<Option<Value>> {
        let data = self.object_data(object)?;
        if data.has_side_descriptors(self.heap.extras_arena()) {
            return None;
        }
        let Some(slot) = self.shape_slot(data.shape(), atom) else {
            return Some(None);
        };
        if self.slot_attributes(data, slot)?.accessor {
            return None;
        }
        Some(Some(self.heap.property_get(data, slot.index())?))
    }

    /// The length of a plain dense array whose `push` and `pop` reduce to appending to and
    /// removing from its element vector: it is extensible, unfrozen, holds no indexed
    /// descriptors or sparse elements, is no arguments object and has a writable `length`.
    /// `None` leaves every other receiver to the generic algorithms.
    pub fn dense_array_length(&self, this: Value) -> Option<usize> {
        let object = self.heap.array(this)?;
        if object.holds_ordinary_elements(self.heap.extras_arena()) {
            return Some(object.element_len(self.heap.extras_arena(), self.heap.element_arena()));
        }
        if object.has_indexed_descriptors(self.heap.extras_arena())
            || object.is_frozen(self.heap.extras_arena())
            || !object.is_extensible(self.heap.extras_arena())
            || object.is_arguments_object(self.heap.extras_arena())
            || self.heap.sparse_length(this).is_some()
        {
            return None;
        }
        let length = object.element_len(self.heap.extras_arena(), self.heap.element_arena());
        // An array's `length` keeps non-default attributes only as a recorded descriptor.
        if object.has_length_descriptor(self.heap.extras_arena())
            && self
                .property_attributes(this, PropertyKey::string(self.atom.length))
                .is_some_and(|attributes| !attributes.writable)
        {
            return None;
        }
        Some(length)
    }

    /// The elements `range` of an array whose indices there are present own data elements:
    /// it holds no indexed descriptors, sparse storage or arguments mapping, and no hole in
    /// `range`. HasProperty and Get of each such index read the element and observe nothing.
    #[quench_macros::test_visible]
    pub(super) fn present_dense_elements(
        &self,
        this: Value,
        range: std::ops::Range<usize>,
    ) -> Option<std::borrow::Cow<'_, [Value]>> {
        let elements = match self.array_read_view(this)? {
            std::borrow::Cow::Borrowed(all) => std::borrow::Cow::Borrowed(all.get(range)?),
            std::borrow::Cow::Owned(all) => std::borrow::Cow::Owned(all.get(range)?.to_vec()),
        };
        if !elements.iter().all(|value| !value.is_deleted()) {
            return None;
        }
        Some(elements)
    }

    pub(super) fn coerce_relative_index(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        length: usize,
    ) -> Result<usize, JsError> {
        Ok(crate::units::relative_index(
            self.to_number(p, value)?,
            length,
        ))
    }
}
