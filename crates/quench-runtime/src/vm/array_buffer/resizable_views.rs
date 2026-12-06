//! ArrayBuffer builtins: resizable views.

use super::*;

impl Vm {
    pub(in crate::vm) fn array_buffer_out_of_bounds(
        &self,
        buffer: Value,
        offset: usize,
        length: usize,
    ) -> bool {
        match self.core.heap.get(buffer) {
            Some(Cell::ArrayBuffer {
                bytes, detached, ..
            }) => *detached || offset.saturating_add(length) > bytes.len(),
            _ => true,
        }
    }

    pub(in crate::vm) fn array_buffer_resizable(&self, buffer: Value) -> bool {
        matches!(
            self.core.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                resizable: true,
                ..
            })
        )
    }

    pub(in crate::vm) fn array_buffer_resize_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (immutable, detached, shared, resizable, max_byte_length) =
            match self.core.heap.get(this) {
                Some(Cell::ArrayBuffer {
                    immutable,
                    detached,
                    shared,
                    resizable,
                    max_byte_length,
                    ..
                }) => (*immutable, *detached, *shared, *resizable, *max_byte_length),
                _ => {
                    return Err(self.type_error(p, "ArrayBuffer.resize receiver is invalid".into()));
                }
            };
        if immutable {
            return Err(self.type_error(p, "cannot resize an immutable ArrayBuffer".into()));
        }
        let requested =
            self.array_buffer_to_index(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if shared || detached || !resizable {
            return Err(self.type_error(p, "ArrayBuffer is not resizable".into()));
        }
        if requested > max_byte_length {
            return Err(self.range_error(p, "ArrayBuffer resize exceeds maxByteLength".into()));
        }
        self.resize_bytes(p, this, requested)?;
        Ok(Value::UNDEFINED)
    }

    /// Replaces the bytes of the resizable buffer `this` with a zeroed copy of `requested` bytes,
    /// keeping the first bytes it had.
    fn resize_bytes(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        requested: usize,
    ) -> Result<(), JsError> {
        let can_resize = matches!(
            self.core.heap.get(this),
            Some(Cell::ArrayBuffer {
                shared: false,
                detached: false,
                immutable: false,
                resizable: true,
                max_byte_length,
                ..
            }) if requested <= *max_byte_length
        );
        if !can_resize {
            return Err(self.type_error(p, "ArrayBuffer is not resizable".into()));
        }
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(this) else {
            unreachable!("receiver validated before mutation");
        };
        let previous = bytes.clone();
        let before = previous.capacity();
        let mut resized = self.array_buffer_zeroed_bytes(p, requested)?;
        let copy_length = previous.len().min(requested);
        resized[..copy_length].copy_from_slice(&previous.read()[..copy_length]);
        let after = resized.capacity();
        let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get_mut(this) else {
            unreachable!("receiver validated before mutation");
        };
        *bytes = resized.into();
        self.core.heap.adjust_external_bytes(before, after);
        Ok(())
    }

    pub(in crate::vm) fn shared_array_buffer_grow_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let requested =
            self.array_buffer_to_index(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let (current_length, max_length, shared, detached, resizable) =
            match self.core.heap.get(this) {
                Some(Cell::ArrayBuffer {
                    bytes,
                    shared,
                    detached,
                    max_byte_length,
                    resizable,
                    ..
                }) => (
                    bytes.len(),
                    *max_byte_length,
                    *shared,
                    *detached,
                    *resizable,
                ),
                _ => {
                    return Err(
                        self.type_error(p, "SharedArrayBuffer.grow receiver is invalid".into())
                    );
                }
            };
        if !shared || detached || !resizable {
            return Err(self.type_error(p, "SharedArrayBuffer is not growable".into()));
        }
        if requested < current_length || requested > max_length {
            return Err(self.range_error(p, "SharedArrayBuffer grow length is out of range".into()));
        }
        self.grow_bytes(p, this, requested)?;
        Ok(Value::UNDEFINED)
    }

    /// Grows the SharedArrayBuffer `this` to `requested` bytes through its shared backing, or
    /// resizes an owned buffer's storage.
    fn grow_bytes(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        requested: usize,
    ) -> Result<(), JsError> {
        if let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(this)
            && let Some(backing) = bytes.shared_backing()
        {
            backing
                .grow(requested)
                .map_err(|_| self.range_error(p, "SharedArrayBuffer grow failed".into()))?;
            return Ok(());
        }
        let (before, after) = {
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get_mut(this) else {
                unreachable!("grow receiver validated before mutation");
            };
            let before = bytes.capacity();
            bytes.owned_mut().resize(requested, 0);
            (before, bytes.capacity())
        };
        self.core.heap.adjust_external_bytes(before, after);
        Ok(())
    }
}
