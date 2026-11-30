//! ArrayBuffer builtins: buffer transfer.

use super::*;

impl Vm {
    pub(in crate::vm) fn detach_array_buffer_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let buffer = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (shared, detached, wasm_view) = match self.heap.get(buffer) {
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
            self.heap.get(buffer),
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
        let length = match self.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared: receiver_shared,
                detached,
                ..
            }) if *receiver_shared == shared && !detached => bytes.len(),
            _ => {
                let name = if shared {
                    "SharedArrayBuffer"
                } else {
                    "ArrayBuffer"
                };
                return Err(self.type_error(p, format!("{name}.slice receiver is invalid")));
            }
        };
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
        let count = end.saturating_sub(start);
        let constructor_atom = self.runtime_atoms.constructor;
        let constructor = self.get_property(p, this, constructor_atom)?;
        let species = if constructor.is_undefined() {
            None
        } else {
            if constructor.is_null() || self.object_data(constructor).is_none() {
                return Err(self.type_error(p, "ArrayBuffer constructor must be an object".into()));
            }
            let species = self.species_of(p, constructor)?;
            if species.is_null() || species.is_undefined() {
                None
            } else {
                Some(species)
            }
        };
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
        let (result_bytes, result_shared, result_detached, result_immutable) =
            match self.heap.get(result) {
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
        // Coercions and species construction can detach, resize, or write the
        // source. Its current backing store is authoritative at the copy step.
        let source_bytes = match self.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => bytes.to_vec(),
            _ => return Err(self.type_error(p, "ArrayBuffer was detached during slice".into())),
        };
        let copy_count = count.min(source_bytes.len().saturating_sub(start));
        if copy_count != 0
            && let Some(Cell::ArrayBuffer {
                bytes: destination, ..
            }) = self.heap.get_mut(result)
        {
            destination.make_mut()[..copy_count]
                .copy_from_slice(&source_bytes[start..start + copy_count]);
        }
        Ok(result)
    }

    pub(in crate::vm) fn array_buffer_transfer_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        preserve_resizability: bool,
        immutable_result: bool,
    ) -> Result<Value, JsError> {
        let (bytes, shared, max_byte_length, resizable) = match self.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared,
                max_byte_length,
                resizable,
                ..
            }) => (bytes.clone(), *shared, *max_byte_length, *resizable),
            _ => return Err(self.type_error(p, "ArrayBuffer.transfer receiver is invalid".into())),
        };
        if shared {
            return Err(self.type_error(p, "ArrayBuffer transfer requires an ArrayBuffer".into()));
        }
        let length = args
            .first()
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.array_buffer_to_index(p, value))
            .transpose()?
            .unwrap_or(bytes.len());
        let (detached, immutable, bytes) = match self.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                detached,
                immutable,
                ..
            }) => (*detached, *immutable, bytes.clone()),
            _ => (true, true, Default::default()),
        };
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
        if preserve_resizability && resizable && length > max_byte_length {
            return Err(self.range_error(p, "ArrayBuffer length exceeds maxByteLength".into()));
        }
        let mut copied_bytes = Vec::new();
        copied_bytes
            .try_reserve_exact(length)
            .map_err(|_| self.range_error(p, "ArrayBuffer length is too large".into()))?;
        copied_bytes.resize(length, 0);
        let copied = bytes.len().min(length);
        copied_bytes[..copied].copy_from_slice(&bytes.read()[..copied]);
        let result_max_byte_length = if preserve_resizability && resizable {
            max_byte_length
        } else {
            length
        };
        let result = self.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(
                self.array_buffer_intrinsic_prototype(false),
            )),
            bytes: copied_bytes.into(),
            shared: false,
            detached: false,
            max_byte_length: result_max_byte_length,
            resizable: preserve_resizability && resizable,
            immutable: immutable_result,
        });
        self.detach_array_buffer(this);
        Ok(result)
    }

    /// DetachArrayBuffer once the caller has checked the detach key: releases the bytes.
    pub(in crate::vm) fn detach_array_buffer(&mut self, buffer: Value) {
        if let Some(Cell::ArrayBuffer {
            bytes, detached, ..
        }) = self.heap.get_mut(buffer)
        {
            let before = std::mem::take(bytes).capacity();
            *detached = true;
            // The views over the bytes are detached with them: code holding one retires.
            crate::heap::live_view_changed();
            self.heap.adjust_external_bytes(before, 0);
        }
    }

    pub(in crate::vm) fn array_buffer_slice_immutable_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source_length = match self.heap.get(this) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared: false,
                detached: false,
                ..
            }) => bytes.len(),
            _ => {
                return Err(self.type_error(
                    p,
                    "sliceToImmutable requires an attached ArrayBuffer".into(),
                ));
            }
        };
        let start = args
            .first()
            .copied()
            .map(|value| self.to_relative_index(p, value, source_length))
            .transpose()?
            .unwrap_or(0);
        let end = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.to_relative_index(p, value, source_length))
            .transpose()?
            .unwrap_or(source_length)
            .max(start);
        let (source_bytes, detached) = match self.heap.get(this) {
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
        Ok(self.heap.alloc(Cell::ArrayBuffer {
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
