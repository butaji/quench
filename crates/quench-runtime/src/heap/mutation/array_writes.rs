//! Unlogged array element writes: each stores into, or grows, an array's backing where the write
//! barrier logs nothing (`unlogged_array_mut`). The backing never leaves the heap; each method
//! returns only the answer its caller needs.

use crate::heap::Heap;
use crate::value::Value;
use crate::vm::index::mutable_array_elements;

impl Heap {
    /// Stores `value` at element `index` of the array `array` when its backing is the array's
    /// alone and `index` is below its length. `None` otherwise: the caller stores through the
    /// general path.
    pub(crate) fn unlogged_array_store_unique(
        &mut self,
        array: Value,
        index: usize,
        value: Value,
    ) -> Option<()> {
        let (record, extras, arena) = self.unlogged_array_mut(array, value)?;
        let elements = record.elements_mut(extras, arena).unique_mut(arena)?;
        (index < elements.len(arena)).then(|| elements.set(arena, index, value))
    }

    /// The backing of the array `array` for an in-place store by a loop region, as its first
    /// element, length and capacity. `None` unless the backing is the array's alone.
    pub(crate) fn unlogged_array_storage(
        &mut self,
        array: Value,
    ) -> Option<(*mut Value, usize, usize)> {
        let (record, extras, arena) = self.unlogged_array_mut(array, Value::integer(0))?;
        let elements = record.elements_mut(extras, arena);
        if elements.owner_count(arena) != 1 {
            return None;
        }
        let elements = mutable_array_elements(elements, arena);
        Some((elements.as_mut_ptr(arena), elements.len(arena), elements.capacity(arena)))
    }

    /// Makes room for one more element in the backing of the array `array` when the backing is
    /// the array's alone, charging the growth toward the next collection. Returns the room the
    /// backing holds; `None` for a shared backing.
    pub(crate) fn unlogged_array_reserve_append(&mut self, array: Value) -> Option<usize> {
        let (record, extras, arena) = self.unlogged_array_mut(array, Value::integer(0))?;
        let elements = record.elements_mut(extras, arena);
        if elements.owner_count(arena) != 1 {
            return None;
        }
        // A double backing keeps its kind (`ArrayElements::reserve_double`).
        let before = elements.capacity(arena);
        let room = if elements.is_double(arena) {
            elements.reserve_double(arena, 1);
            elements.capacity(arena)
        } else {
            let elements = mutable_array_elements(elements, arena);
            elements.reserve(arena, 1);
            elements.capacity(arena)
        };
        self.charge_payload_growth((room - before) * std::mem::size_of::<Value>());
        Some(room)
    }
}
