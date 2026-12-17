//! Mutation-edge operations (slice 4): each writes an array's elements, length or holes through `Mutation`.
//!
//! Every method announces the change first (`Object::elements_mut`, which retires the array storage
//! proofs and the prototype readers), then writes. The raw backing is never handed out.

use super::Mutation;
use crate::heap::array_proofs::retire_array_storage_proofs;
use crate::heap::{ArrayElements, ElementArena, UniqueElements};
use crate::value::Value;
use std::marker::PhantomData;
use std::ops::Range;

/// The writable view a loop tier holds of an exclusive backing: its first value, its length and
/// its capacity. It borrows the edge that made it, so it cannot outlive that edge.
pub struct WideView<'m> {
    first: *mut Value,
    len: usize,
    capacity: usize,
    edge: PhantomData<&'m mut ()>,
}

impl WideView<'_> {
    /// The number of values the view covers.
    pub fn len(&self) -> usize {
        self.len
    }

    /// The capacity of the backing the view covers.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The value at `index`, when the view covers it.
    pub fn get(&self, index: usize) -> Option<Value> {
        // SAFETY: an index below `len` names an initialized value of the exclusive backing.
        (index < self.len).then(|| unsafe { *self.first.add(index) })
    }

    /// Overwrites the value at `index`, when the view covers it; `false` changes nothing.
    pub fn set(&mut self, index: usize, value: Value) -> bool {
        if index >= self.len {
            return false;
        }
        // SAFETY: an index below `len` names an initialized value of the exclusive backing, which
        // the edge's borrow keeps unique.
        unsafe { self.first.add(index).write(value) };
        true
    }

    /// The base of the view, for the loop tier's code-emission edge: the one escape of the view.
    ///
    /// # Safety
    /// The pointer is valid for `len` values only while the edge that made this view is alive, and
    /// only until the next change that retires the array storage proofs. The caller holds it across
    /// no other write to the array's elements.
    pub unsafe fn base(&self) -> *mut Value {
        self.first
    }
}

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

    /// A writable view of an exclusive backing, for a loop tier's stores; `None` where the backing
    /// is shared. The view's creation announces the change, which retires the array storage proofs.
    pub(crate) fn exclusive_wide_view(&mut self) -> Option<WideView<'_>> {
        let (backing, arena) = self.elements_for_change();
        if backing.owner_count(&*arena) != 1 {
            return None;
        }
        let unique = backing.make_mut(arena);
        Some(WideView {
            first: unique.as_mut_ptr(arena),
            len: unique.len(arena),
            capacity: unique.capacity(arena),
            edge: PhantomData,
        })
    }

    /// A view of the elements for an in-place store by a loop region: the elements must be
    /// ordinary, with no prototype's dependents reading them, and an exclusive backing.
    pub(crate) fn ordinary_wide_view(&mut self) -> Option<WideView<'_>> {
        if !self.object.holds_ordinary_elements(self.extras)
            || self.object.was_used_as_prototype(self.extras)
        {
            return None;
        }
        self.exclusive_wide_view()
    }

    /// Stores `value` inline at `index` when the inline payload takes it (`ArrayObject::try_store_inline`);
    /// `false` changes nothing. The write barrier is applied by the edge's mint (`array_store_mutation`).
    pub(crate) fn store_inline(&mut self, index: usize, value: Value) -> bool {
        self.object.try_store_inline_element(index, value)
    }

    /// Moves the inline elements of this array into an element run. The storage changes, so the
    /// array storage proofs retire first.
    pub(crate) fn materialize_inline(&mut self) {
        if self.object.is_inline_array_elements() {
            retire_array_storage_proofs();
            self.object.materialize_inline_array_elements(self.elements);
        }
    }

    /// Moves this array's young elements out of the nursery (`ArrayElements::survive_nursery`). The
    /// values stay the same, so no proof or dependent retires.
    pub(crate) fn survive_nursery(&mut self) {
        if !self.object.is_inline_array_elements() {
            self.object
                .elements_raw_mut_where(true, self.extras, self.elements)
                .survive_nursery(self.elements);
        }
    }

    /// Narrows this array's backing in place, answering the bytes saved (`ArrayElements::narrow_in_place`).
    /// The values stay the same, so no proof or dependent retires.
    pub(crate) fn narrow_elements(&mut self) -> usize {
        if self.object.is_inline_array_elements() {
            return 0;
        }
        self.object
            .elements_raw_mut_where(true, self.extras, self.elements)
            .narrow_in_place(self.elements)
    }

    /// Widens the encoded backing of the indexed store (`ArrayElements::widen`), retiring the array
    /// storage proofs first. An inline array and a backing that is already wide are left as they are.
    pub(crate) fn widen_elements(&mut self, array: bool) {
        if (array && self.object.is_inline_array_elements())
            || !self.object.elements_where(array, self.extras).is_encoded(self.elements)
        {
            return;
        }
        retire_array_storage_proofs();
        self.object
            .elements_raw_mut_where(array, self.extras, self.elements)
            .widen(self.elements);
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

    /// Ensures empty dense storage uses a 1-based `ArrayElements` backing.
    pub(crate) fn ensure_one_based_elements(&mut self) {
        let is_array = self.object.is_array();
        if self.object.element_len_where(is_array, self.extras, self.elements) == 0
            && !self.object.is_one_based_array(self.extras, self.elements)
        {
            self.replace_elements(ArrayElements::new_one_based());
        }
    }

    /// Grows dense 1-based storage to `new_len` (when larger) and moves `moved` `(key, value)` pairs in.
    pub(crate) fn promote_one_based_elements(
        &mut self,
        new_len: usize,
        moved: impl IntoIterator<Item = (usize, Value)>,
    ) -> usize {
        self.ensure_one_based_elements();
        let (unique, arena) = self.unique_for_change();
        capacity_grown(unique, arena, |unique, arena| {
            let dense_len = unique.len(arena);
            if new_len > dense_len {
                unique.resize(arena, new_len, Value::DELETED);
            }
            for (key, value) in moved {
                if let Some(slot) = key.checked_sub(1)
                    && slot < unique.len(arena)
                {
                    unique.set(arena, slot, value);
                }
            }
        })
    }
}
