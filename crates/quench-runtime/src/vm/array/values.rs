//! One immutable array borrow for a raw value list. The borrow ends before
//! the callee runs, so no element address survives a mutation or collection.

use crate::heap::{ArrayObject, Heap, SparseElements};
use crate::vm::CallArguments;
use crate::{JsError, Value};

pub(in crate::vm) struct ArrayValues<'a> {
    heap: &'a Heap,
    object: &'a ArrayObject,
    sparse: Option<&'a SparseElements>,
}

impl<'a> ArrayValues<'a> {
    #[inline]
    pub(in crate::vm) fn bind(heap: &'a Heap, array: Value) -> Option<Self> {
        let object = heap.array(array)?;
        let sparse = object.sparse(heap.extras_arena());
        Some(Self {
            heap,
            object,
            sparse,
        })
    }

    #[inline]
    pub(in crate::vm) fn get(&self, index: usize) -> Value {
        self.object
            .element_at(index, self.heap.extras_arena(), self.heap.element_arena())
            .filter(|value| !value.is_deleted())
            .or_else(|| {
                self.sparse?
                    .values
                    .get(&index)
                    .copied()
                    .filter(|value| !value.is_deleted())
            })
            .unwrap_or(Value::UNDEFINED)
    }

    pub(in crate::vm) fn iter(&self) -> impl ExactSizeIterator<Item = Value> + '_ {
        let length = self.sparse.map_or_else(
            || {
                self.object
                    .element_len(self.heap.extras_arena(), self.heap.element_arena())
            },
            |sparse| sparse.length,
        );
        (0..length).map(|index| self.get(index))
    }

    /// Only an entire wide, hole-free list can be copied as a register window.
    /// A sparse length can extend or truncate the backing.
    fn packed(&self) -> Option<&[Value]> {
        if self.sparse.is_some() {
            return None;
        }
        let elements = self.object.elements_if_backed(self.heap.extras_arena())?;
        let arena = self.heap.element_arena();
        let values = elements.wide_values(arena)?;
        (elements.holds_no_hole(arena) || !values.iter().any(|word| word.is_deleted()))
            .then_some(values)
    }

    #[inline]
    pub(in crate::vm) fn arguments(self) -> CallArguments {
        match self.packed() {
            Some(values) => CallArguments::from_slice(values),
            None => CallArguments::from_values(self.iter()),
        }
    }
}

impl super::Vm {
    pub(in crate::vm) fn array_value_list(&self, array: Value) -> Result<ArrayValues<'_>, JsError> {
        ArrayValues::bind(&self.heap, array)
            .ok_or_else(|| JsError("modern array method receiver is not array".into()))
    }
}

#[cfg(test)]
#[path = "values/tests.rs"]
mod tests;
