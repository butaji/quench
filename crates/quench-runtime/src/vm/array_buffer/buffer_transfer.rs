//! ArrayBuffer builtins: buffer transfer.

use super::*;

impl Vm {
    pub(in crate::vm) fn detach_array_buffer_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let buffer = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (shared, detached, wasm_view) = match self.core.heap.get(buffer) {
            Some(Cell::ArrayBuffer {
                shared,
                bytes,
                detached,
                ..
            }) => (*shared, *detached, bytes.is_wasm_view()),
            _ => {
                return Err(self.type_error(p, "detachArrayBuffer requires an ArrayBuffer".into()));
            }
        };
        if shared {
            return Err(self.type_error(p, "cannot detach a SharedArrayBuffer".into()));
        }
        if wasm_view {
            return Err(self.type_error(p, "cannot detach a WebAssembly.Memory buffer".into()));
        }
        if self
            .object_data(buffer)
            .is_some_and(Object::is_structured_transfer_forbidden)
        {
            return Err(self.type_error(
                p,
                "Provided key doesn't match [[ArrayBufferDetachKey]]".into(),
            ));
        }
        if !detached {
            self.detach_array_buffer(buffer);
        }
        Ok(Value::UNDEFINED)
    }

    pub(in crate::vm) fn array_buffer_detached(&self, buffer: Value) -> bool {
        matches!(
            self.core.heap.get(buffer),
            Some(Cell::ArrayBuffer { detached: true, .. })
        )
    }

    pub(in crate::vm) fn array_buffer_slice_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        shared: bool,
    ) -> Result<Value, JsError> {
        let length = self.slice_source_length(p, this, shared)?;
        let (start, end) = self.slice_range(p, args, length)?;
        let count = end.saturating_sub(start);
        let species = self.array_buffer_species(p, this)?;
        let result = if let Some(species) = species {
            if !self.is_constructable(species) {
                return Err(self.type_error(p, "ArrayBuffer species is not a constructor".into()));
            }
            self.construct_value_with_new_target(
                p,
                species,
                species,
                &[Value::number(count as f64)],
            )?
        } else {
            self.new_fixed_array_buffer(p, count, shared)?
        };
        self.check_slice_result(p, this, result, shared, count)?;
        // Coercions and species construction can detach, resize, or write the
        // source. Its current backing store is authoritative at the copy step.
        let source_bytes = self.slice_source_bytes(p, this)?;
        let copy_count = count.min(source_bytes.len().saturating_sub(start));
        self.copy_slice_bytes(result, &source_bytes, start, copy_count);
        Ok(result)
    }

    /// The byte length of the buffer `slice` reads, checking its receiver.
    fn slice_source_length(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        shared: bool,
    ) -> Result<usize, JsError> {
        match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared: receiver_shared,
                detached,
                ..
            }) if *receiver_shared == shared && !detached => Ok(bytes.len()),
            _ => {
                let name = if shared {
                    "SharedArrayBuffer"
                } else {
                    "ArrayBuffer"
                };
                Err(self.type_error(p, format!("{name}.slice receiver is invalid")))
            }
        }
    }

    /// The clamped `start` and `end` of a `slice` over a buffer of `length` bytes.
    fn slice_range(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        length: usize,
    ) -> Result<(usize, usize), JsError> {
        let start = args
            .first()
            .copied()
            .map(|value| self.to_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(0);
        let end = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.to_relative_index(p, value, length))
            .transpose()?
            .unwrap_or(length);
        Ok((start, end))
    }

    /// The species constructor a `slice` builds its result with, `None` for the default.
    fn array_buffer_species(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Option<Value>, JsError> {
        let constructor_atom = self.atom_state.runtime_atoms.constructor;
        let constructor = self.get_property(p, this, constructor_atom)?;
        if constructor.is_undefined() {
            return Ok(None);
        }
        if constructor.is_null() || self.object_data(constructor).is_none() {
            return Err(self.type_error(p, "ArrayBuffer constructor must be an object".into()));
        }
        let species = self.species_of(p, constructor)?;
        if species.is_null() || species.is_undefined() {
            Ok(None)
        } else {
            Ok(Some(species))
        }
    }

    /// Checks that `result` is a fresh, unshared, usable buffer of at least `count` bytes.
    fn check_slice_result(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        result: Value,
        shared: bool,
        count: usize,
    ) -> Result<(), JsError> {
        let (result_bytes, result_shared, result_detached, result_immutable) =
            match self.core.heap.get(result) {
                Some(Cell::ArrayBuffer {
                    bytes,
                    shared,
                    detached,
                    immutable,
                    ..
                }) => (bytes.clone(), *shared, *detached, *immutable),
                _ => {
                    return Err(
                        self.type_error(p, "ArrayBuffer species must return an ArrayBuffer".into())
                    );
                }
            };
        if self.array_buffers_share_data_block(result, this)
            || result_shared != shared
            || result_detached
            || result_immutable
        {
            return Err(self.type_error(p, "ArrayBuffer species returned an invalid buffer".into()));
        }
        if result_bytes.len() < count {
            return Err(self.type_error(p, "ArrayBuffer species returned a short buffer".into()));
        }
        Ok(())
    }

    /// A copy of the source buffer's current bytes, or a TypeError once it is detached.
    fn slice_source_bytes(&mut self, p: &ResidualProgram, this: Value) -> Result<Vec<u8>, JsError> {
        match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => Ok(bytes.to_vec()),
            _ => Err(self.type_error(p, "ArrayBuffer was detached during slice".into())),
        }
    }

    /// Copies `copy_count` bytes of `source` from `start` into the start of `result`.
    fn copy_slice_bytes(&mut self, result: Value, source: &[u8], start: usize, copy_count: usize) {
        if copy_count != 0
            && let Some(Cell::ArrayBuffer {
                bytes: destination, ..
            }) = self.core.heap.get_mut(result)
        {
            destination.make_mut()[..copy_count]
                .copy_from_slice(&source[start..start + copy_count]);
        }
    }

    pub(in crate::vm) fn array_buffer_transfer_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        preserve_resizability: bool,
        immutable_result: bool,
    ) -> Result<Value, JsError> {
        let (bytes, shared, max_byte_length, resizable) = self.transfer_source_fields(p, this)?;
        if shared {
            return Err(self.type_error(p, "ArrayBuffer transfer requires an ArrayBuffer".into()));
        }
        let length = self.transfer_length(p, args, bytes.len())?;
        let (detached, immutable, bytes) = match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached,
                immutable,
                ..
            }) => (*detached, *immutable, bytes.clone()),
            _ => (true, true, Default::default()),
        };
        self.check_transfer_source(p, this, detached, immutable, &bytes)?;
        if preserve_resizability && resizable && length > max_byte_length {
            return Err(self.range_error(p, "ArrayBuffer length exceeds maxByteLength".into()));
        }
        let copied_bytes = self.copy_transfer_bytes(p, &bytes, length)?;
        let result = self.alloc_transferred_buffer(
            copied_bytes,
            length,
            max_byte_length,
            preserve_resizability && resizable,
            immutable_result,
        );
        self.detach_array_buffer(this);
        Ok(result)
    }

    /// The length a `transfer` gives its result: its first argument, or the source's length.
    fn transfer_length(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        source_length: usize,
    ) -> Result<usize, JsError> {
        args.first()
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.array_buffer_to_index(p, value))
            .transpose()
            .map(|length| length.unwrap_or(source_length))
    }

    /// Refuses a `transfer` of a source that is detached, immutable, a wasm view, or not detachable.
    fn check_transfer_source(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        detached: bool,
        immutable: bool,
        bytes: &crate::heap::BufferBytes,
    ) -> Result<(), JsError> {
        if self
            .object_data(this)
            .is_some_and(Object::is_structured_transfer_forbidden)
        {
            return Err(self.type_error(
                p,
                "ArrayBuffer is not detachable and could not be cloned.".into(),
            ));
        }
        if detached || immutable || bytes.is_wasm_view() {
            return Err(self.type_error(p, "ArrayBuffer is not transferable".into()));
        }
        Ok(())
    }

    /// A zeroed buffer of `length` bytes holding the first of the source's bytes that fit.
    fn copy_transfer_bytes(
        &mut self,
        p: &ResidualProgram,
        bytes: &crate::heap::BufferBytes,
        length: usize,
    ) -> Result<Vec<u8>, JsError> {
        let mut copied_bytes = Vec::new();
        copied_bytes
            .try_reserve_exact(length)
            .map_err(|_| self.range_error(p, "ArrayBuffer length is too large".into()))?;
        copied_bytes.resize(length, 0);
        let copied = bytes.len().min(length);
        copied_bytes[..copied].copy_from_slice(&bytes.read()[..copied]);
        Ok(copied_bytes)
    }

    /// The bytes, shared flag, maximum length, and resizability of a `transfer` receiver.
    fn transfer_source_fields(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<(crate::heap::BufferBytes, bool, usize, bool), JsError> {
        match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared,
                max_byte_length,
                resizable,
                ..
            }) => Ok((bytes.clone(), *shared, *max_byte_length, *resizable)),
            _ => Err(self.type_error(p, "ArrayBuffer.transfer receiver is invalid".into())),
        }
    }

    /// Allocates the buffer a `transfer` returns, owning `bytes` of `length`. A result that keeps
    /// the source's resizability (`keep_resizable`) also keeps its maximum length.
    fn alloc_transferred_buffer(
        &mut self,
        bytes: Vec<u8>,
        length: usize,
        source_max_byte_length: usize,
        keep_resizable: bool,
        immutable: bool,
    ) -> Value {
        let max_byte_length = if keep_resizable {
            source_max_byte_length
        } else {
            length
        };
        self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(
                self.array_buffer_intrinsic_prototype(false),
            )),
            bytes: bytes.into(),
            shared: false,
            detached: false,
            max_byte_length,
            resizable: keep_resizable,
            immutable,
        })
    }

    /// DetachArrayBuffer once the caller has checked the detach key: releases the bytes.
    pub(in crate::vm) fn detach_array_buffer(&mut self, buffer: Value) {
        if let Some(Cell::ArrayBuffer {
            bytes, detached, ..
        }) = self.core.heap.get_mut(buffer)
        {
            let before = std::mem::take(bytes).capacity();
            *detached = true;
            // The views over the bytes are detached with them: code holding one retires.
            crate::heap::live_view_changed();
            self.core.heap.adjust_external_bytes(before, 0);
        }
    }

    pub(in crate::vm) fn array_buffer_slice_immutable_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source_length = self.immutable_slice_source_length(p, this)?;
        let (start, end) = self.slice_range(p, args, source_length)?;
        self.immutable_slice_of(p, this, start, end.max(start))
    }

    /// The byte length of the attached, unshared buffer `sliceToImmutable` reads.
    fn immutable_slice_source_length(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<usize, JsError> {
        match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared: false,
                detached: false,
                ..
            }) => Ok(bytes.len()),
            _ => Err(self.type_error(
                p,
                "sliceToImmutable requires an attached ArrayBuffer".into(),
            )),
        }
    }

    /// The immutable buffer of the source's bytes from `start` to `end`, copied after the
    /// coercions that produced them.
    fn immutable_slice_of(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        start: usize,
        end: usize,
    ) -> Result<Value, JsError> {
        let (source_bytes, detached) = match self.core.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes, detached, ..
            }) => (bytes.to_vec(), *detached),
            _ => (Default::default(), true),
        };
        if detached {
            return Err(self.type_error(p, "ArrayBuffer was detached during coercion".into()));
        }
        if source_bytes.len() < end {
            return Err(self.range_error(p, "ArrayBuffer was resized during coercion".into()));
        }
        let count = end - start;
        let mut bytes = self.array_buffer_zeroed_bytes(p, count)?;
        bytes.copy_from_slice(&source_bytes[start..end]);
        Ok(self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(
                self.array_buffer_intrinsic_prototype(false),
            )),
            bytes: bytes.into(),
            shared: false,
            detached: false,
            max_byte_length: count,
            resizable: false,
            immutable: true,
        }))
    }
}
