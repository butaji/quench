//! The elements of an `Array` construction's record (`Made::Elements`): its arguments, or, for a lone
//! argument that may be a Number, the length of an array of holes.

use super::super::abstract_frame::Slot;
use super::super::abstract_objects::{ELEMENTS, undefined};
use super::super::abstract_stage::Abstract;
use super::Passed;
use crate::typed_ir::Type;

/// Stores the elements of the record a construction makes: every argument, except that a lone
/// argument is the length where it may be a Number (`lone_length`).
pub(super) fn array_elements(stage: &mut Abstract, record: Slot, passed: &Passed) {
    match passed.listed.as_slice() {
        [length] if passed.rest == undefined() => lone_length(stage, record, *length),
        _ => {
            for value in passed.values() {
                stage.named_store(record, ELEMENTS, value);
            }
        }
    }
}

/// A lone argument that may be a Number makes an array of holes, `undefined` elements; where it is
/// an int32 constant the holes are a dense length (`made_dense`). Any other argument is an element
/// too, with the holes it may also make.
fn lone_length(stage: &mut Abstract, record: Slot, length: Slot) {
    stage.named_store(record, ELEMENTS, undefined());
    if !length.ty.is_subtype(Type::NUMBER) {
        stage.named_store(record, ELEMENTS, length);
    } else if let Some(size) = constant_length(length) {
        stage.made_dense(record, size);
    }
}

/// The length `length` names where it is one int32 constant, dense up to the longest run of holes a
/// dense array holds (`MAX_DENSE_ARRAY_HOLE_LENGTH`); `None` where it is none, or where the array
/// would be sparse.
fn constant_length(length: Slot) -> Option<u32> {
    let range = length.ty.int_range().or_else(|| length.value.reals().int32())?;
    let exact = u32::try_from(range.min).ok().filter(|_| range.min == range.max)?;
    (usize::try_from(exact).ok()? <= crate::heap::MAX_DENSE_ARRAY_HOLE_LENGTH).then_some(exact)
}
