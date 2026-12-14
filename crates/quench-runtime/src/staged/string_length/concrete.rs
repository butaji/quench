//! Interpreter bindings for the staged length rows. Only the live heap
//! can supply the backing records and the fallback text.
use super::{StringBases, length_of, record_length};
use crate::Value;
use crate::staged::Concrete;

/// The interpreter consumes the unboxed count for sequence borders, truth and
/// length properties. Only strings without a stored count need their units.
#[inline]
pub(crate) fn concrete_string_length(heap: &crate::heap::Heap, value: Value) -> Option<usize> {
    if let Some(bases) = heap.string_bases() {
        let mut stage = Concrete::new(std::ptr::null());
        if let Some(count) = record_length(&mut stage, bases.records, value.to_bits(), ()) {
            return Some(count as usize);
        }
    }
    heap.flat_text(value).map(|text| text.units().len())
}

/// The interpreter's `length_of` of `value`, among the array records at `arrays` and the string
/// records in `strings`.
#[inline(always)]
pub(crate) fn concrete_length_of(
    arrays: *const crate::heap::ArrayObject,
    strings: StringBases<u64>,
    value: Value,
) -> Option<Value> {
    let mut stage = Concrete::new(std::ptr::null());
    length_of(&mut stage, (arrays as u64, strings), value.to_bits(), ()).map(Value::from_bits)
}
