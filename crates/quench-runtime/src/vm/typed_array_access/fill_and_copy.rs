//! TypedArray element access: fill and copy.

use super::*;

impl Vm {
    /// Coercion and live-view checks precede this effect-free non-shared fast path.
    pub(in crate::vm) fn typed_array_fill_elements(
        &mut self,
        object: Value,
        start: usize,
        end: usize,
        value: &TypedArrayElement,
    ) -> bool {
        if start >= end {
            return true;
        }
        let Some(Cell::TypedArray {
            object: view,
            buffer,
            length,
        }) = self.heap.get(object)
        else {
            return false;
        };
        let view = TypedArrayView {
            kind: view.native.kind(),
            buffer: *buffer,
            offset: view.offset,
            length: *length,
        };
        self.fill_view_elements(view, start, end, value)
    }

    /// `typed_array_fill_elements` on a view already read: one buffer read for the checks (attached,
    /// not shared, the view's length covering `end`), one encoding of the value, one buffer write.
    /// A 1-byte kind fills with a memset; a wider one with its encoded element repeated by doubling
    /// `copy_within` copies, so a long fill makes O(log n) copy calls rather than one per element.
    pub(super) fn fill_view_elements(
        &mut self,
        view: TypedArrayView,
        start: usize,
        end: usize,
        value: &TypedArrayElement,
    ) -> bool {
        let width = view.kind.width();
        let Some(Cell::ArrayBuffer {
            bytes,
            detached: false,
            shared: false,
            ..
        }) = self.heap.get(view.buffer)
        else {
            return false;
        };
        let Some(elements) = view.length.within(view.offset, width, bytes.len()) else {
            return false;
        };
        if end > elements {
            return false;
        }
        let encoded = Self::typed_array_element_bytes(view.kind, value);
        let element = &encoded[..width];
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get_mut(view.buffer) else {
            return false;
        };
        let mut store = bytes.make_mut();
        let Some(span) = store.get_mut(view.offset + start * width..view.offset + end * width)
        else {
            return false;
        };
        if width == 1 || element.iter().all(|byte| *byte == element[0]) {
            span.fill(element[0]);
        } else {
            span[..width].copy_from_slice(element);
            let mut filled = width;
            while filled < span.len() {
                let count = filled.min(span.len() - filled);
                span.copy_within(..count, filled);
                filled += count;
            }
        }
        true
    }

    /// Copies validated views without guest effects; callers retain roots for both views.
    pub(in crate::vm) fn typed_array_copy_elements(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        target: Value,
        target_start: usize,
        length: usize,
    ) -> Result<(), JsError> {
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(source) else {
            unreachable!("typed copy source was validated");
        };
        let (source_kind, source_buffer, source_offset) =
            (object.native.kind(), *buffer, object.offset);
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(target) else {
            unreachable!("typed copy target was validated");
        };
        let (target_kind, target_buffer, target_offset) =
            (object.native.kind(), *buffer, object.offset);
        if source_kind.is_bigint() != target_kind.is_bigint() {
            return Err(self.type_error(p, super::super::operations::MIXED_BIGINT_TYPES.into()));
        }
        if source_kind == target_kind {
            let target_offset = target_offset + target_start * target_kind.width();
            let byte_length = length * source_kind.width();
            self.copy_same_kind_bytes(
                source_buffer,
                target_buffer,
                source_offset,
                target_offset,
                byte_length,
            );
            return Ok(());
        }
        if !source_kind.is_bigint()
            && self.typed_array_convert_numbers(
                source_buffer,
                source_offset,
                source_kind,
                target_buffer,
                target_offset + target_start * target_kind.width(),
                target_kind,
                length,
            )
        {
            return Ok(());
        }
        self.copy_converted_elements(
            p,
            source,
            target,
            target_start,
            length,
            target_kind,
            source_buffer,
            target_buffer,
        )
    }

    /// Copies `byte_length` bytes between two buffers of the same element kind, a snapshot of
    /// overlapping source bytes when they share a data block.
    fn copy_same_kind_bytes(
        &mut self,
        source_buffer: Value,
        target_buffer: Value,
        source_offset: usize,
        target_offset: usize,
        byte_length: usize,
    ) {
        if self.array_buffers_share_data_block(source_buffer, target_buffer) {
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get_mut(target_buffer) else {
                unreachable!("typed copy backing buffer was validated");
            };
            // Set snapshots overlapping source bytes, unlike slice's forward copy.
            if let Some(backing) = bytes.shared_backing() {
                // Growth can leave source and target with different visible prefixes
                // of the same data block. The source range was checked on its view.
                backing.copy_from(
                    &backing,
                    source_offset..source_offset + byte_length,
                    target_offset..target_offset + byte_length,
                );
            } else {
                bytes
                    .make_mut()
                    .copy_within(source_offset..source_offset + byte_length, target_offset);
            }
        } else {
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get(source_buffer) else {
                unreachable!("typed copy source backing buffer was validated");
            };
            let source_bytes = bytes.read()[source_offset..source_offset + byte_length].to_vec();
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get_mut(target_buffer) else {
                unreachable!("typed copy target backing buffer was validated");
            };
            bytes.make_mut()[target_offset..target_offset + byte_length]
                .copy_from_slice(&source_bytes);
        }
    }

    /// Copies `length` elements from `source` into `target` at `target_start`, converting each one
    /// to the target's kind (snapshotting them first when the buffers share a data block).
    fn copy_converted_elements(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        target: Value,
        target_start: usize,
        length: usize,
        target_kind: TypedArrayKind,
        source_buffer: Value,
        target_buffer: Value,
    ) -> Result<(), JsError> {
        let snapshot = if self.array_buffers_share_data_block(source_buffer, target_buffer) {
            let mut values = Vec::with_capacity(length);
            for index in 0..length {
                let value = self.typed_array_get(source, index).unwrap();
                values.push(self.typed_array_convert_value(p, target_kind, value)?);
            }
            Some(values)
        } else {
            None
        };
        for index in 0..length {
            let converted;
            let value = if let Some(values) = &snapshot {
                &values[index]
            } else {
                let value = self.typed_array_get(source, index).unwrap();
                converted = self.typed_array_convert_value(p, target_kind, value)?;
                &converted
            };
            self.typed_array_write_element(target, target_start + index, value);
        }
        Ok(())
    }
}
