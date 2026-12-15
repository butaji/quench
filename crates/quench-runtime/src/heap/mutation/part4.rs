//! Mutation-edge operations (slice 4): each writes an array's elements, length or holes through `Mutation`.
//!
//! Every method announces the change first (`Object::elements_mut`, which retires the array storage
//! proofs and the prototype readers), then writes. The raw backing is never handed out.

use super::Mutation;
use crate::heap::{ArrayElements, ElementArena, UniqueElements};
use crate::value::Value;
use std::ops::Range;

/// The capacity `write` grew `unique` by, in values.
fn capacity_grown(
    unique: &mut UniqueElements,
    arena: &mut ElementArena,
    write: impl FnOnce(&mut UniqueElements, &mut ElementArena),
) -> usize {
    let before = unique.capacity(arena);
    write(unique, arena);
    unique.capacity(arena) - before
}

impl Mutation<'_> {
    /// The backing and its arena for a change, announced first.
    fn elements_for_change(&mut self) -> (&mut ArrayElements, &mut ElementArena) {
        let backing = self.object.elements_mut(self.extras, self.elements);
        (backing, self.elements)
    }

    /// The backing made unshared for a write, with its arena.
    fn unique_for_change(&mut self) -> (&mut UniqueElements, &mut ElementArena) {
        let (backing, arena) = self.elements_for_change();
        (backing.make_mut(arena), arena)
    }

    /// Stores `value` at element `index`: in place where the backing takes it, else in an unshared backing.
    pub(crate) fn write_element(&mut self, index: usize, value: Value) {
        let (backing, arena) = self.elements_for_change();
        if !backing.replace_in_place(arena, index, value) {
            backing.make_mut(arena).set(arena, index, value);
        }
    }

    /// Stores `value` at `index` in place where this array's own backing takes it; `false` changes
    /// nothing, and no dependent retires (the store changes no run).
    pub(crate) fn replace_array_element_in_place(&mut self, index: usize, value: Value) -> bool {
        self.object
            .replace_element_in_place_where(true, index, value, self.extras, self.elements)
    }

    /// Appends `value`, answering the capacity the append grew by.
    pub(crate) fn push_element(&mut self, value: Value) -> usize {
        let (unique, arena) = self.unique_for_change();
        capacity_grown(unique, arena, |unique, arena| unique.push(arena, value))
    }

    /// Appends the Number `value` to a double backing (`ArrayElements::push_double`), answering the
    /// capacity it grew by; `None` changes no element.
    pub(crate) fn push_double_element(&mut self, value: Value) -> Option<usize> {
        let (backing, arena) = self.elements_for_change();
        let mut grown = 0;
        backing.push_double(arena, value, &mut grown).then_some(grown)
    }

    /// Appends every value of `values`; answers the capacity it grew by.
    pub(crate) fn extend_elements(&mut self, values: &[Value]) -> usize {
        let (unique, arena) = self.unique_for_change();
        capacity_grown(unique, arena, |unique, arena| unique.extend_from_slice(arena, values))
    }

    /// Appends `value` after holes that pad the elements up to `index`; answers the capacity it grew by.
    pub(crate) fn append_after_holes(&mut self, index: usize, value: Value) -> usize {
        let (unique, arena) = self.unique_for_change();
        capacity_grown(unique, arena, |unique, arena| {
            while unique.len(arena) < index {
                unique.push(arena, Value::DELETED);
            }
            unique.push(arena, value);
        })
    }

    /// Removes and answers the last element.
    pub(crate) fn pop_element(&mut self) -> Option<Value> {
        let (unique, arena) = self.unique_for_change();
        unique.pop(arena)
    }

    /// Removes the element at `index`, answering it.
    pub(crate) fn remove_element(&mut self, index: usize) -> Value {
        let (unique, arena) = self.unique_for_change();
        unique.remove(arena, index)
    }

    /// Shortens the elements to `len`.
    pub(crate) fn truncate_elements(&mut self, len: usize) {
        let (unique, arena) = self.unique_for_change();
        unique.truncate(arena, len);
    }

    /// Sets the length to `len`, filling new elements with `value`; answers the capacity it grew by.
    pub(crate) fn resize_elements(&mut self, len: usize, value: Value) -> usize {
        let (unique, arena) = self.unique_for_change();
        capacity_grown(unique, arena, |unique, arena| unique.resize(arena, len, value))
    }

    /// Overwrites the elements of `range` with `value`.
    pub(crate) fn fill_elements(&mut self, range: Range<usize>, value: Value) {
        let (unique, arena) = self.unique_for_change();
        unique.fill(arena, range, value);
    }

    /// Replaces the elements of `range` with `values` (`Vec::splice`).
    pub(crate) fn splice_elements(&mut self, range: Range<usize>, values: &[Value]) {
        let (unique, arena) = self.unique_for_change();
        unique.splice(arena, range, values);
    }

    /// Copies `values` over the elements from `start`.
    pub(crate) fn copy_elements_from(&mut self, start: usize, values: &[Value]) {
        let (unique, arena) = self.unique_for_change();
        unique.copy_from(arena, start, values);
    }

    /// Reverses the elements when they hold no hole; `false` changes nothing.
    pub(crate) fn reverse_elements_unless_holed(&mut self) -> bool {
        let (unique, arena) = self.unique_for_change();
        unique.reverse_unless_holed(arena)
    }

    /// Reserves room for one more value in a backing this array alone owns, keeping its kind, and
    /// answers the capacity before and after; `None` changes nothing where the backing is shared.
    pub(crate) fn reserve_exclusive_element(&mut self) -> Option<(usize, usize)> {
        let (backing, arena) = self.elements_for_change();
        if backing.owner_count(&*arena) != 1 {
            return None;
        }
        let before = backing.capacity(&*arena);
        if backing.is_double(&*arena) {
            backing.reserve_double(arena, 1);
        } else {
            backing.make_mut(arena).reserve(arena, 1);
        }
        Some((before, backing.capacity(&*arena)))
    }

    /// The first value, length and capacity of an exclusive backing, for a loop tier's stores;
    /// `None` where the backing is shared.
    pub(crate) fn exclusive_wide_view(&mut self) -> Option<(*mut Value, usize, usize)> {
        let (backing, arena) = self.elements_for_change();
        if backing.owner_count(&*arena) != 1 {
            return None;
        }
        let unique = backing.make_mut(arena);
        Some((unique.as_mut_ptr(arena), unique.len(arena), unique.capacity(arena)))
    }

    /// The first value and length of the elements for an in-place store by a loop region: the
    /// elements must be ordinary, with no prototype's dependents reading them, and an exclusive backing.
    pub(crate) fn ordinary_wide_view(&mut self) -> Option<(*mut Value, usize)> {
        if !self.object.holds_ordinary_elements(self.extras)
            || self.object.was_used_as_prototype(self.extras)
        {
            return None;
        }
        self.exclusive_wide_view().map(|(first, len, _)| (first, len))
    }

    /// Takes the backing away, leaving the shared empty run; the taken one keeps its owner.
    pub(crate) fn take_elements(&mut self) -> ArrayElements {
        let (backing, _) = self.elements_for_change();
        std::mem::replace(backing, ArrayElements::new())
    }

    /// Replaces the backing with `fresh`, giving up the old one's owner.
    pub(crate) fn replace_elements(&mut self, fresh: ArrayElements) {
        let (backing, arena) = self.elements_for_change();
        std::mem::replace(backing, fresh).release(arena);
    }

    /// Moves the sparse entries `sparse` into dense storage of `length` holes, keeping those that
    /// land on a hole or past the old dense length; answers the capacity it grew by.
    pub(crate) fn materialize_dense(
        &mut self,
        length: usize,
        sparse: impl IntoIterator<Item = (usize, Value)>,
    ) -> usize {
        let (unique, arena) = self.unique_for_change();
        let dense_length = unique.len(arena);
        capacity_grown(unique, arena, |unique, arena| {
            unique.resize(arena, length, Value::DELETED);
            for (index, value) in sparse {
                if index < length
                    && (index >= dense_length || unique.values(&*arena)[index].is_deleted())
                {
                    unique.set(arena, index, value);
                }
            }
        })
    }
}
