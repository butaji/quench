//! Wasm cells that box their cold facts: globals, memories, host functions and object slots.

use super::*;

/// A global's cold facts, boxed with its object part so the cell stays compact.
#[derive(Clone, Debug)]
pub(crate) struct WasmGlobalHeader {
    pub(crate) object: Object,
    pub(crate) declarations: crate::WasmTypes,
}

/// A memory's cold facts, boxed with its object part so the cell stays compact.
#[derive(Clone, Debug)]
pub struct WasmMemoryHeader {
    pub(crate) object: Object,
    pub ty: wasmparser::MemoryType,
}

/// The internal slot of a `Cell::WasmObject`.
#[derive(Clone)]
pub(crate) enum WasmObjectSlot {
    Module(Box<crate::WasmModule>),
    /// The frozen exports object of an instance; its bindings stay alive through it.
    Instance {
        exports: Value,
    },
}

impl std::fmt::Debug for WasmObjectSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Module(_) => f.write_str("Module"),
            Self::Instance { exports } => f
                .debug_struct("Instance")
                .field("exports", exports)
                .finish(),
        }
    }
}

/// What a Wasm host function runs: an embedder operation, or a JavaScript callable
/// imported through the `WebAssembly` namespace.
#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(crate) enum WasmHostTarget {
    Host(crate::WasmHostFunctionId),
    Js(Value),
    /// Exact Emscripten `HEAPU8.copyWithin(dest, src, src + num)` body, with the
    /// mutable captured view location retained so each call observes memory growth.
    JsEmscriptenMemcpy(Box<WasmHostMemcpyTarget>),
}

#[quench_macros::test_visible]
#[derive(Clone, Debug)]
pub(crate) struct WasmHostMemcpyTarget {
    pub(crate) function: Value,
    pub(crate) view_environment: Value,
    pub(crate) view_slot: usize,
}
