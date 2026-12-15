//! In-place fast paths for `%TypedArray%.prototype.at`, `indexOf`, `includes` and `fill`: each
//! completes the call with no guest code and no raised error, or answers `None` so the general
//! native runs. Every path reads or writes a fixed-length view of an attached, non-resizable
//! buffer, whose length cannot change during the call.
use super::super::typed_array_access::TypedArrayElement;
use crate::heap::BufferState;
use super::super::*;

use crate::vm::array_indexed::NOT_FOUND;

/// The two searches `plain_typed_search` runs: `indexOf` matches by strict equality, `includes`
/// by SameValueZero, under which a NaN matches a NaN.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Search {
    IndexOf,
    Includes,
}

impl Vm {
    /// `%TypedArray%.prototype.at` (`Native::TypedArrayAt`): the element at an int32 index, which
    /// a negative index counts from the end, as a Number; `undefined` past either end. `None`
    /// for a BigInt kind or an index that is not an int32.
    pub fn plain_typed_at(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        if native != Native::TypedArrayAt {
            return None;
        }
        let view = self.typed_array_view(receiver)?;
        let length = view.plain_fixed_length(&self.heap)?;
        let index = args.first()?.as_int()?;
        match crate::staged::typed_elements::element_at(f64::from(index), length) {
            Some(position) => self.typed_array_number_element(receiver, position),
            None => Some(Value::UNDEFINED),
        }
    }

    /// `%TypedArray%.prototype.indexOf` (`Native::Uint8ArrayIndexOf`): the first index at or after
    /// `fromIndex` whose element is strictly equal to the Number search value, or -1. Any non-BigInt
    /// view; a NaN search never matches.
    pub fn plain_typed_index_of(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        if native != Native::Uint8ArrayIndexOf {
            return None;
        }
        self.plain_typed_search(Search::IndexOf, receiver, args)
    }

    /// `%TypedArray%.prototype.includes` (`Native::Uint8ArrayIncludes`): as `plain_typed_index_of`
    /// but by SameValueZero, so a NaN search matches a NaN element of a Float64 view.
    pub fn plain_typed_includes(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        if native != Native::Uint8ArrayIncludes {
            return None;
        }
        self.plain_typed_search(Search::Includes, receiver, args)
    }

    /// `%TypedArray%.prototype.fill` (`Native::Uint8ArrayFill`): a Number value written over the
    /// range `[start, end)`, whose bounds are absent, undefined or int32 and clamped as `fill`
    /// clamps them. The element conversion is the kind's (`typed_array_element_bytes`: ToUint8,
    /// ToUint8Clamp, ToInt32 and so on). Returns the receiver. `None` for a BigInt kind, a value
    /// that is not a Number, an immutable buffer or a shared one.
    pub fn plain_typed_fill(
        &mut self,
        native: Native,
        receiver: Value,
        args: &[Value],
    ) -> Option<Value> {
        if native != Native::Uint8ArrayFill {
            return None;
        }
        let view = self.typed_array_view(receiver)?;
        let length = view.plain_fixed_length(&self.heap)?;
        if matches!(
            self.heap.get(view.buffer),
            Some(Cell::ArrayBuffer {
                state: BufferState::Immutable,
                ..
            })
        ) {
            return None;
        }
        let mut operands = args.iter();
        let number = operands.next()?.as_number()?;
        let (start, end) = fill_range(operands.next(), operands.next(), length)?;
        self.typed_array_fill_elements(receiver, start, end, &TypedArrayElement::Number(number))
            .then_some(receiver)
    }

    /// The answer `indexOf` and `includes` share: the search over the owned bytes of the view,
    /// from `fromIndex`. `None` for a receiver, element kind, search value or `fromIndex` the
    /// plain path does not read.
    fn plain_typed_search(&self, mode: Search, receiver: Value, args: &[Value]) -> Option<Value> {
        let view = self.typed_array_view(receiver)?;
        let length = view.plain_fixed_length(&self.heap)?;
        let search = args.first()?.as_number()?;
        let from = relative_bound(args.get(1), 0, length)?;
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get(view.buffer) else {
            return None;
        };
        let elements = bytes.owned()?.get(view.byte_range(length))?;
        let found = crate::staged::typed_elements::find_number_element(
            elements,
            view.kind,
            from,
            search,
            mode == Search::Includes,
        );
        Some(match mode {
            Search::IndexOf => Value::number(found.map_or(NOT_FOUND, |index| index as f64)),
            Search::Includes => Value::boolean(found.is_some()),
        })
    }
}

/// A bound of `fill` or of a search, resolved against `length`: `default` when absent or
/// undefined, else the int32 relative index (`crate::units::relative_index`). `None` for any
/// other value, whose ToIntegerOrInfinity may run guest code.
fn relative_bound(bound: Option<&Value>, default: usize, length: usize) -> Option<usize> {
    match bound.copied().filter(|value| !value.is_undefined()) {
        Some(value) => Some(crate::units::relative_index(
            f64::from(value.as_int()?),
            length,
        )),
        None => Some(default),
    }
}

/// The `[start, end)` range `fill` writes: `start` from the first bound (default 0) and `end`
/// from the second (default `length`), with `end` never before `start`.
fn fill_range(start: Option<&Value>, end: Option<&Value>, length: usize) -> Option<(usize, usize)> {
    let start = relative_bound(start, 0, length)?;
    let end = relative_bound(end, length, length)?.max(start);
    Some((start, end))
}
