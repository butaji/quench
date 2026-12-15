//! Interpreter bindings for the staged length rows. Only the live heap
//! can supply the backing records and the fallback text.
use super::{length_of, record_length};
use crate::Value;
use crate::staged::Concrete;

/// The interpreter consumes the unboxed count for sequence borders, truth and
/// length properties. Only strings without a stored count need their units.
#[inline]
pub(crate) fn concrete_string_length(heap: &crate::heap::Heap, value: Value) -> Option<usize> {
    let mut stage = Concrete::reading(heap);
    if let Some(count) = record_length(&mut stage, value.to_bits(), ()) {
        return Some(count as usize);
    }
    heap.flat_text(value).map(|text| text.units().len())
}

/// The interpreter's `length_of` of `value`, among the array records and string records of `heap`.
pub(crate) fn concrete_length_of(heap: &crate::heap::Heap, value: Value) -> Option<Value> {
    let mut stage = Concrete::reading(heap);
    length_of(&mut stage, value.to_bits(), ()).map(Value::from_bits)
}
