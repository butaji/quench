//! TypedArray slice copies: the byte and element copies of `slice` into its species result.

use super::*;

impl Vm {
    /// Copies `byte_count` bytes of `buffer` from `source_offset` to `target_offset` of
    /// `target_buffer`, forward even when the ranges overlap.
    pub(super) fn copy_typed_slice_bytes(
        &mut self,
        buffer: Value,
        target_buffer: Value,
        source_offset: usize,
        target_offset: usize,
        byte_count: usize,
    ) {
        if buffer == target_buffer {
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get_mut(buffer) else {
                unreachable!("validated typed array backing buffer");
            };
            let mut bytes = bytes.make_mut();
            // Slice copies forward even when species returns an overlapping view.
            for index in 0..byte_count {
                bytes[target_offset + index] = bytes[source_offset + index];
            }
        } else {
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(buffer) else {
                unreachable!("validated typed array backing buffer");
            };
            let source_bytes = bytes.read()[source_offset..source_offset + byte_count].to_vec();
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get_mut(target_buffer)
            else {
                unreachable!("validated species backing buffer");
            };
            bytes.make_mut()[target_offset..target_offset + byte_count]
                .copy_from_slice(&source_bytes);
        }
    }

    pub(super) fn typed_array_copy_slice(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        target: Value,
        target_buffer: Value,
        buffer: Value,
        start: usize,
        copy_count: usize,
    ) -> Result<(), JsError> {
        let source_kind = self.typed_array_kind(this).unwrap();
        if copy_count > 0 && self.typed_array_kind(target) == Some(source_kind) {
            let source_offset =
                self.typed_array_byte_offset(this).unwrap() + start * source_kind.width();
            let target_offset = self.typed_array_byte_offset(target).unwrap();
            let byte_count = copy_count * source_kind.width();
            self.copy_typed_slice_bytes(
                buffer,
                target_buffer,
                source_offset,
                target_offset,
                byte_count,
            );
        } else {
            for index in 0..copy_count {
                let value = self
                    .typed_array_get(this, start + index)
                    .unwrap_or(Value::UNDEFINED);
                self.typed_array_set(p, target, index, value)?;
            }
        }
        Ok(())
    }
}
