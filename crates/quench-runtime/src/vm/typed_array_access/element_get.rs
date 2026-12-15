//! TypedArray element access: element get.

use super::*;
use crate::heap::BufferState;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn typed_array_get(&mut self, object: Value, index: usize) -> Option<Value> {
        let view = self.typed_array_view(object)?;
        let kind = view.kind;
        if let Some(number) = self.staged_typed_number(object, kind, index) {
            return Some(Value::number(number));
        }
        let Some(bytes) = self.typed_field(&view, index) else {
            return Some(Value::UNDEFINED);
        };
        Some(if kind.is_bigint() {
            self.bigint_element(kind, bytes)
        } else {
            Value::number(element_number(
                kind,
                &bytes[..kind.width()],
                NATIVE_LITTLE_ENDIAN,
            ))
        })
    }

    /// The first index in `from..end` of the typed array `object` whose element is the Number
    /// `search` (strictly, or under `nan_matches` as SameValueZero), read over its attached bytes:
    /// the search core `staged::typed_elements::find_number_element` over the elements the
    /// general element read would answer. An element past the view's length or of a detached
    /// buffer matches nothing, as `typed_array_get` answers `undefined` for it.
    pub(in crate::vm) fn typed_array_find_number(
        &self,
        object: Value,
        from: usize,
        end: usize,
        search: f64,
        nan_matches: bool,
    ) -> Option<usize> {
        let view = self.typed_array_view(object)?;
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get(view.buffer)
        else {
            return None;
        };
        if state.detached() {
            return None;
        }
        let bytes = bytes.read();
        let end = end.min(view.length_within(bytes.len()));
        let elements = bytes.get(view.offset..view.offset + end * view.kind.width())?;
        find_number_element(elements, view.kind, from, search, nan_matches)
    }
}
