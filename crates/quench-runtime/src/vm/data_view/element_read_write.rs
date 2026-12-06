//! DataView builtins: element read write.

use super::*;

impl Vm {
    pub(super) fn data_view_write_error(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
        offset: usize,
        length: usize,
    ) -> JsError {
        if self.array_buffer_detached(buffer) {
            self.type_error(p, "Detached DataView".into())
        } else if self.array_buffer_out_of_bounds(buffer, offset, length) {
            self.type_error(p, "DataView is out of bounds".into())
        } else {
            self.range_error(p, "Offset is outside the bounds of the DataView".into())
        }
    }

    /// The `width` bytes at `index` as an unsigned integer in the given byte order: one read
    /// of the buffer for the whole field (`staged::typed_view::data_view_bits`).
    pub(super) fn data_view_read(
        &self,
        buffer: Value,
        index: usize,
        width: usize,
        little_endian: bool,
    ) -> Result<u64, JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(buffer) else {
            return Err(JsError("DataView buffer is invalid".into()));
        };
        let bytes = bytes.read();
        crate::staged::typed_view::data_view_bits(&bytes[..], index, width, little_endian)
            .ok_or_else(|| JsError("DataView byte offset is out of range".into()))
    }

    /// Writes the low `width` bytes of `value` at `index` in the given byte order: one write
    /// of the buffer for the whole field (`staged::typed_view::data_view_store_bits`).
    pub(super) fn data_view_write(
        &mut self,
        buffer: Value,
        index: usize,
        width: usize,
        value: u64,
        little_endian: bool,
    ) -> Result<(), JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.buffer_bytes_mut(buffer) else {
            return Err(JsError("DataView buffer is invalid".into()));
        };
        let mut guard = bytes.make_mut();
        crate::staged::typed_view::data_view_store_bits(
            &mut guard[..],
            index,
            width,
            value,
            little_endian,
        )
        .ok_or_else(|| JsError("DataView byte offset is out of range".into()))
    }

    /// The Number of the element `kind` at `index` of `buffer` in the given byte order: the
    /// same body as the fast path's read (`staged::typed_view::data_view_get`).
    pub(super) fn data_view_read_number(
        &self,
        buffer: Value,
        index: usize,
        kind: TypedArrayKind,
        little_endian: bool,
    ) -> Result<f64, JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(buffer) else {
            return Err(JsError("DataView buffer is invalid".into()));
        };
        let bytes = bytes.read();
        crate::staged::typed_view::data_view_get(&bytes[..], index, kind, little_endian)
            .ok_or_else(|| JsError("DataView byte offset is out of range".into()))
    }

    /// Writes the Number `value` as the element `kind` at `index` of `buffer` in the given byte
    /// order: the same body as the fast path's write (`staged::typed_view::data_view_set`).
    pub(super) fn data_view_write_number(
        &mut self,
        buffer: Value,
        index: usize,
        kind: TypedArrayKind,
        value: f64,
        little_endian: bool,
    ) -> Result<(), JsError> {
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.buffer_bytes_mut(buffer) else {
            return Err(JsError("DataView buffer is invalid".into()));
        };
        let mut guard = bytes.make_mut();
        crate::staged::typed_view::data_view_set(&mut guard[..], index, kind, value, little_endian)
            .ok_or_else(|| JsError("DataView byte offset is out of range".into()))
    }
}
