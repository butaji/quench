//! WebAssembly JS API: emscripten memcpy.

use super::*;
use crate::heap::BufferState;

/// The arguments of an Emscripten `memcpy`: destination, source and byte count.
pub(super) const EMSCRIPTEN_MEMCPY_ARITY: usize = 3;

/// The position, among an Emscripten `memcpy`'s arguments, of the byte count the copy moves.
pub(super) const EMSCRIPTEN_MEMCPY_COUNT_ARGUMENT: usize = 2;

impl Vm {
    /// Copy the canonical Emscripten helper's bytes directly only when its
    /// current captured view is the full, live view of the active unshared
    /// Wasm memory. All other cases retain the existing JS/typed-array path.
    pub(super) fn try_emscripten_memcpy_same_memory(
        &mut self,
        view: Value,
        current_memory: Value,
        signature: &crate::WasmSignature,
        args: &[Value],
        copy_within_atom: crate::bytecode::Atom,
    ) -> Result<bool, JsError> {
        if signature.params.as_slice() != [WasmType::I32, WasmType::I32, WasmType::I32]
            || !signature.results.is_empty()
            || args.len() != EMSCRIPTEN_MEMCPY_ARITY
        {
            return Ok(false);
        }

        let mut indices = [0i32; EMSCRIPTEN_MEMCPY_ARITY];
        for (index, argument) in args.iter().copied().enumerate() {
            let WasmValue::I32(value) = self.decode_wasm_value(argument, WasmType::I32)? else {
                return Ok(false);
            };
            indices[index] = value;
        }
        Ok(self.try_emscripten_memcpy_same_memory_raw(
            view,
            current_memory,
            indices,
            copy_within_atom,
        ))
    }

    pub(super) fn try_emscripten_memcpy_same_memory_raw(
        &mut self,
        view: Value,
        current_memory: Value,
        indices: [i32; EMSCRIPTEN_MEMCPY_ARITY],
        copy_within_atom: crate::bytecode::Atom,
    ) -> bool {
        if !self.can_inline_emscripten_memcpy(view, copy_within_atom) {
            return false;
        }
        let Some((base, memory_length)) =
            crate::vm::engine_calls::direct_memory(self, current_memory)
        else {
            return false;
        };
        if !self.is_full_live_view_of_memory(view, current_memory, memory_length) {
            return false;
        }
        let target = crate::units::relative_index(f64::from(indices[0]), memory_length);
        let start = crate::units::relative_index(f64::from(indices[1]), memory_length);
        let raw_end = f64::from(indices[1]) + f64::from(indices[EMSCRIPTEN_MEMCPY_COUNT_ARGUMENT]);
        let end = crate::units::relative_index(raw_end, memory_length);
        let count = end.saturating_sub(start).min(memory_length - target);
        if count > 0 {
            // SAFETY: the active memory is unshared; the current live view
            // names that exact allocation, and target/start/count are clamped
            // to its current length. The compiled caller is suspended here.
            unsafe {
                std::ptr::copy(base.add(start), base.add(target), count);
            }
        }
        true
    }

    /// Whether `view` is the full, live view of the unshared Wasm memory `current_memory`, whose
    /// length is `memory_length`: a Uint8 view at offset zero of the memory's own buffer.
    fn is_full_live_view_of_memory(
        &self,
        view: Value,
        current_memory: Value,
        memory_length: usize,
    ) -> bool {
        let Some(view_buffer) = self.zero_offset_uint8_buffer(view) else {
            return false;
        };
        self.typed_array_length(view) == Some(memory_length)
            && self.wasm_buffer_length(current_memory, view_buffer) == Some(memory_length)
    }

    /// The buffer of a Uint8 view at offset zero, if `view` is one.
    fn zero_offset_uint8_buffer(&self, view: Value) -> Option<Value> {
        match self.heap.get(view) {
            Some(Cell::TypedArray { buffer, object, .. })
                if object.native.kind() == crate::heap::TypedArrayKind::Uint8
                    && object.offset == 0 =>
            {
                Some(*buffer)
            }
            _ => None,
        }
    }

    /// The length of `view_buffer` when it is the unshared, live buffer of the Wasm memory
    /// `current_memory`, a view of the memory's own bytes.
    fn wasm_buffer_length(&self, current_memory: Value, view_buffer: Value) -> Option<usize> {
        let (memory_bytes, memory_buffer) = match self.heap.get(current_memory) {
            Some(Cell::WasmMemory { bytes, buffer, .. }) => (bytes, *buffer),
            _ => return None,
        };
        if memory_buffer.is_undefined() || view_buffer != memory_buffer {
            return None;
        }
        match self.heap.get(view_buffer) {
            Some(Cell::ArrayBuffer { bytes, state, .. })
                if !state.shared()
                    && !state.detached()
                    && !state.immutable()
                    && bytes.is_wasm_view_of(memory_bytes) =>
            {
                Some(bytes.len())
            }
            _ => None,
        }
    }

    /// Whether the exact Emscripten helper call can be inlined without running any
    /// JavaScript during property lookup. Accessors, proxies and customized methods
    /// stay on the ordinary JS call path, which also preserves their caller frames.
    pub(super) fn can_inline_emscripten_memcpy(
        &self,
        view: Value,
        copy_within_atom: crate::bytecode::Atom,
    ) -> bool {
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(view) else {
            return false;
        };
        if object.native.kind() != crate::heap::TypedArrayKind::Uint8
            || self.typed_array_out_of_bounds(view)
            || self.array_buffer_detached(*buffer)
            || matches!(
                self.heap.get(*buffer),
                Some(Cell::ArrayBuffer {
                    state: BufferState::Immutable,
                    ..
                })
            )
        {
            return false;
        }
        self.data_property_without_getter(view, copy_within_atom)
            .is_some_and(|method| {
                matches!(
                    self.heap.function(method),
                    Some(record) if matches!(record.kind(), FunctionKind::Native(Native::Uint8ArrayCopyWithin))
                )
            })
    }
}
