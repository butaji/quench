//! WebAssembly runtime: allocation.

use super::*;

impl Vm {
    /// A new zeroed memory of type `ty`, which is also its `WebAssembly.Memory` object.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn alloc_wasm_memory(
        &mut self,
        ty: wasmparser::MemoryType,
    ) -> Result<Value, JsError> {
        let length = crate::WasmMemory { ty, import: None }
            .byte_length()
            .ok_or_else(|| {
                JsError::validation("Wasm memory allocation exceeds host address space".into())
            })?;
        // An unshared memory32 lives in a guarded reservation in both
        // modes: its pages commit as they are first touched, and growth
        // never copies. Compiled code relies on the guard in place of
        // bounds checks, which covers exactly the bytes past the memory's
        // length only when every length is a whole number of host pages.
        let guarded = (!ty.memory64
            && (ty.page_size() as usize).is_multiple_of(crate::wasm::memory::HOST_PAGE))
        .then(|| crate::wasm::memory::LinearBytes::reserved(length))
        .flatten();
        let bytes = match guarded {
            Some(bytes) => bytes,
            None => {
                let bytes = super::super::array_buffer::zeroed_byte_vec(length)
                    .ok_or_else(|| JsError::validation("Wasm memory allocation failed".into()))?;
                crate::wasm::memory::LinearBytes::heap(bytes)
            }
        };
        Ok(self.core.heap.alloc(Cell::WasmMemory {
            header: Box::new(crate::heap::WasmMemoryHeader {
                object: Self::empty_object(self.object_tables.wasm_js.memory),
                ty,
            }),
            bytes: std::rc::Rc::new(crate::wasm::memory::MemoryStorage::new(bytes, ty.shared)),
            buffer: Value::UNDEFINED,
        }))
    }

    /// A new table of type `ty` with every element `initial`, which is also its
    /// `WebAssembly.Table` object.
    pub(in crate::vm) fn alloc_wasm_table(
        &mut self,
        ty: wasmparser::TableType,
        declarations: crate::WasmTypes,
        initial: Value,
    ) -> Result<Value, JsError> {
        let length = usize::try_from(ty.initial).map_err(|_| {
            JsError::validation("Wasm table size exceeds host address space".into())
        })?;
        let target = self.wasm_element_target(initial);
        let elements = crate::heap::WasmTableElements::filled(length, ty.maximum, initial, target)
            .ok_or_else(|| JsError::validation("Wasm table allocation failed".into()))?;
        Ok(self.core.heap.alloc(Cell::WasmTable {
            object: Box::new(Self::empty_object(self.object_tables.wasm_js.table)),
            table64: ty.table64,
            elements: Box::new(elements),
            element_type: ty.element_type,
            declarations,
        }))
    }

    /// A new global holding the encoded `value`, which is also its `WebAssembly.Global`
    /// object.
    pub(in crate::vm) fn alloc_wasm_global(
        &mut self,
        value: Value,
        ty: crate::WasmType,
        declarations: crate::WasmTypes,
        mutable: bool,
    ) -> Value {
        let bits = self.wasm_global_bits(ty, value);
        self.core.heap.alloc(Cell::WasmGlobal {
            header: Box::new(crate::heap::WasmGlobalHeader {
                object: Self::empty_object(self.object_tables.wasm_js.global),
                declarations,
            }),
            bits,
            ty,
            mutable,
        })
    }

    /// Materializes each element segment's references into an elements cell, the segments' slots in
    /// `environment` starting at `element_base`.
    pub(super) fn allocate_wasm_element_segments(
        &mut self,
        module: &crate::WasmModule,
        environment: Value,
        element_base: usize,
    ) -> Result<(), JsError> {
        for (index, segment) in module.elements.iter().enumerate() {
            let mut values = Vec::new();
            values
                .try_reserve_exact(segment.items.len())
                .map_err(|_| JsError::validation("Wasm element allocation failed".into()))?;
            for value in segment.items.iter() {
                values.push(self.wasm_reference_initializer(module, &value, environment)?);
            }
            // Materializing references can allocate. The instance root owns each
            // completed segment until it is installed in a table or kept passive.
            let elements = self.core.heap.alloc(Cell::WasmElements(values));
            *self
                .heap
                .environment_slot_mut(environment, element_base + index)
                .unwrap() = elements;
        }
        Ok(())
    }
}
