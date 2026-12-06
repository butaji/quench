//! TypedArray element access: kind and bounds.

use super::*;

impl Vm {
    pub(super) fn array_buffer_byte_length(&self, buffer: Value) -> usize {
        match self.core.heap.get(buffer) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => bytes.len(),
            _ => 0,
        }
    }

    /// The kind of the typed array `object`, which picks a site's kind variant
    /// (`typed_element_quick`).
    pub fn typed_array_kind_of(&self, object: Value) -> Option<TypedArrayKind> {
        match self.core.heap.get(object) {
            Some(Cell::TypedArray { object, .. }) => Some(object.native.kind()),
            _ => None,
        }
    }

    pub(in crate::vm) fn typed_array_length(&self, object: Value) -> Option<usize> {
        let (buffer, offset, length, kind) = match self.core.heap.get(object) {
            Some(Cell::TypedArray {
                buffer,
                object,
                length,
            }) => (*buffer, object.offset, *length, object.native.kind()),
            _ => return None,
        };
        Some(match self.core.heap.get(buffer) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => length
                .within(offset, kind.width(), bytes.len())
                .unwrap_or(0),
            _ => 0,
        })
    }

    pub(in crate::vm) fn typed_array_length_is_variable(&self, object: Value) -> bool {
        let Some(Cell::TypedArray { buffer, length, .. }) = self.core.heap.get(object) else {
            return false;
        };
        matches!(
            self.core.heap.get(*buffer),
            Some(Cell::ArrayBuffer {
                shared,
                resizable: true,
                ..
            }) if !shared || length.is_tracking()
        )
    }

    pub(in crate::vm) fn typed_array_out_of_bounds(&self, object: Value) -> bool {
        let Some(Cell::TypedArray {
            buffer,
            object,
            length,
            ..
        }) = self.core.heap.get(object)
        else {
            return false;
        };
        match self.core.heap.get(*buffer) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => length
                .within(object.offset, object.native.kind().width(), bytes.len())
                .is_none(),
            _ => true,
        }
    }

    pub(in crate::vm) fn typed_array_shared(&self, object: Value) -> Option<bool> {
        let buffer = match self.core.heap.get(object) {
            Some(Cell::TypedArray { buffer, .. }) => *buffer,
            _ => return None,
        };
        match self.core.heap.get(buffer) {
            Some(Cell::ArrayBuffer { shared, .. }) => Some(*shared),
            _ => None,
        }
    }

    pub fn typed_array_kind(&self, object: Value) -> Option<TypedArrayKind> {
        match self.core.heap.get(object) {
            Some(Cell::TypedArray { object, .. }) => Some(object.native.kind()),
            _ => None,
        }
    }

    pub(in crate::vm) fn typed_array_byte_offset(&self, object: Value) -> Option<usize> {
        let offset = match self.core.heap.get(object) {
            Some(Cell::TypedArray { object, .. }) => object.offset,
            _ => return None,
        };
        Some(if self.typed_array_out_of_bounds(object) {
            0
        } else {
            offset
        })
    }

    /// Whether `value` is a typed array, whose elements a loop region reads in place
    /// (`typed_array_elements_in_lane`) and a function body has no row for.
    pub fn is_typed_array(&self, value: Value) -> bool {
        self.typed_array_view(value).is_some()
    }

    /// What an element access reads of the typed array `object` before its buffer: one heap
    /// read, where `typed_array_length` and the buffer checks would each make their own.
    /// The bytes of `view`'s element at `index` in an eight-byte word, `None` past the end or of a detached buffer. A store
    /// this heap owns is read in place (`BufferBytes::owned`); a shared one through its lock.
    #[inline]
    pub(super) fn typed_field(&self, view: &TypedArrayView, index: usize) -> Option<[u8; 8]> {
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            ..
        }) = self.core.heap.get(view.buffer)
        else {
            return None;
        };
        let read = |bytes: &[u8]| {
            view.element(index, bytes.len()).map(|start| {
                native_word(
                    &bytes[start..start + view.kind.width()],
                    NATIVE_LITTLE_ENDIAN,
                )
            })
        };
        match bytes.owned() {
            Some(owned) => read(owned),
            None => read(&bytes.read()),
        }
    }

    pub(super) fn typed_array_view(&self, object: Value) -> Option<TypedArrayView> {
        match self.core.heap.get(object) {
            Some(Cell::TypedArray {
                object,
                buffer,
                length,
            }) => Some(TypedArrayView {
                kind: object.native.kind(),
                buffer: *buffer,
                offset: object.offset,
                length: *length,
            }),
            _ => None,
        }
    }

    /// One element encoding serves indexed stores and validated bulk fills.
    #[inline]
    pub(super) fn typed_array_element_bytes(
        kind: TypedArrayKind,
        value: &TypedArrayElement,
    ) -> [u8; MAX_TYPED_ARRAY_ELEMENT_WIDTH] {
        // A Number element is its kind's word (`element_word`): the first `width` bytes, the rest zero.
        if let TypedArrayElement::Number(number) = value
            && !kind.is_bigint()
        {
            return crate::staged::typed_elements::element_word(kind, *number);
        }
        let mut bytes = [0; MAX_TYPED_ARRAY_ELEMENT_WIDTH];
        let number = match value {
            TypedArrayElement::Number(value) => *value,
            _ => 0.0,
        };
        match kind {
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => {
                let TypedArrayElement::BigInt(value) = value else {
                    unreachable!("BigInt content type was validated");
                };
                bytes = value.to_le_bytes();
            }
            _ => store_element_number(
                kind,
                number,
                &mut bytes[..kind.width()],
                NATIVE_LITTLE_ENDIAN,
            ),
        }
        bytes
    }
}
