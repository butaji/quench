//! WebAssembly runtime: memory access.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn wasm_memory(
        &self,
        instance: &crate::WasmInstance,
        index: u32,
    ) -> Result<Value, JsError> {
        instance
            .module
            .memories
            .get(index as usize)
            .ok_or_else(|| JsError::wasm_link("unknown Wasm memory export"))?;
        let environment = self
            .root_value(instance.environment)
            .ok_or_else(|| JsError::wasm_link("invalid Wasm instance root"))?;
        self.core
            .heap
            .environment_slot(
                environment,
                instance
                    .module
                    .layout()
                    .slot(crate::WasmBinding::Memory(index as usize)),
            )
            .ok_or_else(|| JsError::wasm_link("invalid Wasm memory export binding"))
    }

    pub fn wasm_memory_bytes(
        &self,
        memory: Value,
    ) -> Result<crate::wasm::memory::MemoryRead<'_>, JsError> {
        match self.core.heap.get(memory) {
            Some(Cell::WasmMemory { bytes, .. }) => {
                Ok(crate::wasm::memory::MemoryRead::Memory(bytes.lock()))
            }
            Some(Cell::ArrayBuffer {
                bytes,
                detached: false,
                ..
            }) => Ok(crate::wasm::memory::MemoryRead::Buffer(bytes.read())),
            _ => Err(JsError::validation("invalid Wasm memory binding".into())),
        }
    }

    pub(in crate::vm) fn wasm_memory_type(
        &self,
        memory: Value,
    ) -> Result<wasmparser::MemoryType, JsError> {
        match self.core.heap.get(memory) {
            Some(Cell::WasmMemory { header, .. }) => Ok(header.ty),
            _ => Err(JsError::validation("invalid Wasm memory binding".into())),
        }
    }

    /// Runs a staged read rule over the bytes of the linear memory `memory`, on the
    /// interpreter's `ConcreteBytes` stage.
    pub(in crate::vm) fn wasm_memory_read<R>(
        &self,
        memory: Value,
        rule: impl FnOnce(&mut crate::staged::wasm_machine::ConcreteBytes<'_>) -> R,
    ) -> Result<R, JsError> {
        let Some(Cell::WasmMemory { bytes, .. }) = self.core.heap.get(memory) else {
            return Err(JsError::validation("invalid Wasm memory binding".into()));
        };
        let guard = bytes.lock();
        Ok(rule(&mut crate::staged::wasm_machine::ConcreteBytes {
            memory: &guard,
        }))
    }

    /// The log2 of the page size of the Wasm memory `memory`, which `memory.size` counts in;
    /// `None` for a value that is no Wasm memory.
    pub fn wasm_memory_page_bits(&self, memory: Value) -> Option<u32> {
        self.wasm_memory_type(memory)
            .ok()
            .map(|ty| ty.page_size_log2())
    }

    #[inline]
    pub fn wasm_memory_index_type(&self, memory: Value) -> Result<crate::WasmType, JsError> {
        let Some(Cell::WasmMemory { header, .. }) = self.core.heap.get(memory) else {
            return Err(JsError::validation("invalid Wasm memory binding".into()));
        };
        crate::WasmType::from_wasm(header.ty.index_type())
            .ok_or_else(|| JsError::validation("invalid Wasm memory index type".into()))
    }

    pub fn wasm_memory_index(&self, memory: Value, value: Value) -> Result<u64, JsError> {
        self.wasm_index_operand(value, self.wasm_memory_index_type(memory)?)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn wasm_memory_mut(
        &self,
        memory: Value,
    ) -> Result<crate::wasm::memory::MemoryGuard<'_>, JsError> {
        match self.core.heap.get(memory) {
            Some(Cell::WasmMemory { bytes, .. }) => Ok(bytes.lock()),
            _ => Err(JsError::validation(
                "invalid mutable Wasm memory binding".into(),
            )),
        }
    }

    /// Take a Wasm conditional jump. Backward edges are collection safepoints,
    /// like the unconditional `Jump` that closes every loop iteration.
    #[inline(always)]
    pub(in crate::vm) fn wasm_jump(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: crate::bytecode::WideInstruction,
        pc: &mut usize,
        taken: bool,
    ) {
        if taken {
            let target = i.jump_target() as usize;
            let backward = target < *pc;
            *pc = target;
            if backward {
                self.call_stack.frames[f].pc = target;
                self.maybe_collect(p);
            }
        }
    }

    /// Memory32 effective address of a direct access: the i32 operand plus
    /// the static offset, computed without overflow in the 64-bit domain.
    #[inline(always)]
    pub(super) fn wasm_direct_address(
        &self,
        f: usize,
        i: crate::bytecode::WideInstruction,
    ) -> Result<u64, JsError> {
        let address = Self::wasm_u32_operand(self.read(f, i.register_c()))?;
        Ok(u64::from(address) + u64::from(i.imm()))
    }

    /// A scalar load of `access` (its width, its type and its sign) at the address of the
    /// instruction: the memory in `b`, the 32-bit address in `c`, the static offset in `imm`.
    /// Out of bounds traps before any value is written.
    #[inline(always)]
    pub(in crate::vm) fn wasm_direct_load(
        &mut self,
        f: usize,
        i: crate::bytecode::WideInstruction,
        access: crate::staged::wasm_memory::Access,
    ) -> Result<(), JsError> {
        let address = self.wasm_direct_address(f, i)?;
        let memory = self.read(f, i.register_b());
        let value = access
            .read(&self.wasm_memory_bytes(memory)?, address)
            .map_err(JsError::wasm_trap_error)?;
        let value = self.encode_wasm_value(value);
        self.write(f, i.result_register(), value);
        Ok(())
    }

    /// A scalar store of `access` of the value in `a` at the address of the instruction. The
    /// value decodes to the access's type; out of bounds traps before any byte changes.
    #[inline(always)]
    pub(in crate::vm) fn wasm_direct_store(
        &mut self,
        f: usize,
        i: crate::bytecode::WideInstruction,
        access: crate::staged::wasm_memory::Access,
    ) -> Result<(), JsError> {
        let address = self.wasm_direct_address(f, i)?;
        let memory = self.read(f, i.register_b());
        let value = self.decode_wasm_value(self.read(f, i.register_a()), access.ty)?;
        access
            .write(&mut self.wasm_memory_mut(memory)?, address, value)
            .map_err(JsError::wasm_trap_error)
    }

    pub(in crate::vm) fn wasm_u32_operand(value: Value) -> Result<u32, JsError> {
        value
            .as_int()
            .map(|value| value as u32)
            .ok_or_else(|| JsError::validation("invalid Wasm i32 operand".into()))
    }

    /// Copies between two linear memories through their own storage, or gives `None` when `source`
    /// is not a linear memory.
    fn copy_between_wasm_memories(
        &self,
        destination: Value,
        source: Value,
        output: u64,
        input: u64,
        length: u64,
    ) -> Option<Result<(), JsError>> {
        let (
            Some(Cell::WasmMemory {
                bytes: destination_bytes,
                ..
            }),
            Some(Cell::WasmMemory {
                bytes: source_bytes,
                ..
            }),
        ) = (self.core.heap.get(destination), self.core.heap.get(source))
        else {
            return None;
        };
        let mut stage = crate::staged::wasm_machine::ConcretePair {
            destination: destination_bytes,
            source: source_bytes,
        };
        Some(
            crate::staged::wasm_memory::copy_across(&mut stage, output, input, length)
                .map_err(JsError::wasm_trap_error),
        )
    }

    /// Copy memory or immutable data bytes; None is the dropped segment state.
    /// Check both ranges before mutation, including zero-length boundary cases.
    pub fn wasm_copy_bytes(
        &mut self,
        destination: Value,
        source: Option<Value>,
        output: u64,
        input: u64,
        length: u64,
    ) -> Result<(), JsError> {
        if let Some(source) = source
            && let Some(copied) =
                self.copy_between_wasm_memories(destination, source, output, input, length)
        {
            return copied;
        }
        let length = usize::try_from(length)
            .map_err(|_| JsError::wasm_trap_error(crate::WasmTrap::OutOfBoundsMemory))?;
        let available = source
            .map(|source| self.wasm_memory_bytes(source).map(|bytes| bytes.len()))
            .transpose()?
            .unwrap_or(0);
        let input = crate::wasm::memory::checked_range(input, length, available)
            .map_err(JsError::wasm_trap_error)?;
        let output = crate::wasm::memory::checked_range(
            output,
            length,
            self.wasm_memory_bytes(destination)?.len(),
        )
        .map_err(JsError::wasm_trap_error)?;
        if output.is_empty() {
            return Ok(());
        }
        self.copy_wasm_memory_buffer(
            destination,
            source.expect("nonempty source range"),
            input,
            output,
        )
    }

    /// Copies the checked `input` range of the array buffer `source` into the `output` range of the
    /// linear memory `destination`, through the memory's own storage where the two share it.
    fn copy_wasm_memory_buffer(
        &mut self,
        destination: Value,
        source: Value,
        input: std::ops::Range<usize>,
        output: std::ops::Range<usize>,
    ) -> Result<(), JsError> {
        let Some(Cell::WasmMemory {
            bytes: destination, ..
        }) = self.core.heap.get(destination)
        else {
            unreachable!("validated destination binding")
        };
        match self.core.heap.get(source) {
            Some(Cell::ArrayBuffer { bytes: source, .. }) => {
                if source.is_wasm_view_of(destination) {
                    destination.lock().copy_within(input, output.start);
                } else if let (
                    crate::wasm::memory::MemoryStorage::Shared(destination),
                    Some(source),
                ) = (&**destination, source.shared_backing())
                {
                    destination.0.copy_from(&source, input, output);
                } else {
                    destination.lock()[output].copy_from_slice(&source.read()[input]);
                }
            }
            _ => unreachable!("validated source binding"),
        }
        Ok(())
    }

    pub fn wasm_memory_grow(&mut self, memory: Value, delta: u64) -> Result<Option<u64>, JsError> {
        let _order = crate::shared_backing::memory_order();
        let ty = self.wasm_memory_type(memory)?;
        let (page_size, max_byte_length) = (
            ty.page_size() as usize,
            crate::wasm::memory::maximum_bytes(&ty),
        );
        let mut bytes = self.wasm_memory_mut(memory)?;
        let before = bytes.capacity();
        let Some(old_pages) = bytes.grow_pages(delta, page_size, max_byte_length) else {
            return Ok(None);
        };
        let after = bytes.capacity();
        drop(bytes);
        self.core.heap.adjust_external_bytes(before, after);
        self.refresh_wasm_memory_buffer(memory);
        Ok(Some(old_pages))
    }

    /// The buffer viewing the memory's bytes, created on first request. Shared
    /// buffers preserve their accessible prefix when another agent grows the memory.
    pub(in crate::vm) fn wasm_memory_buffer(&mut self, memory: Value) -> Option<Value> {
        let Some(Cell::WasmMemory { bytes, buffer, .. }) = self.core.heap.get(memory) else {
            return None;
        };
        let shared = matches!(&**bytes, crate::wasm::memory::MemoryStorage::Shared(_));
        if !buffer.is_undefined()
            && (!shared
                || matches!(self.core.heap.get(*buffer),
            Some(Cell::ArrayBuffer { bytes: view, .. }) if view.len() == bytes.len()))
        {
            return Some(*buffer);
        }
        let view = crate::heap::BufferBytes::wasm_view(bytes)?;
        let byte_length = view.len();
        let buffer = self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(if shared {
                self.prototypes.shared_array_buffer_proto
            } else {
                self.prototypes.array_buffer_proto
            })),
            bytes: view,
            shared,
            detached: false,
            max_byte_length: byte_length,
            resizable: false,
            immutable: false,
        });
        if let Some(Cell::WasmMemory {
            buffer: current, ..
        }) = self.core.heap.get_mut(memory)
        {
            *current = buffer;
        }
        Some(buffer)
    }

    /// After growth: detaches the buffer viewing the old bytes, so the next request makes
    /// a buffer of the new length.
    pub(super) fn refresh_wasm_memory_buffer(&mut self, memory: Value) {
        let Some(Cell::WasmMemory { buffer, .. }) = self.core.heap.get_mut(memory) else {
            return;
        };
        let previous = std::mem::replace(buffer, Value::UNDEFINED);
        if matches!(
            self.core.heap.get(previous),
            Some(Cell::ArrayBuffer { shared: false, .. })
        ) {
            self.detach_array_buffer(previous);
        }
    }
}
