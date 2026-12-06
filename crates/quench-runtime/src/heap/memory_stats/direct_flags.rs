//! Which direct-record family a live value's identity names, for the composition census.

use crate::heap::CellKind;
use crate::value::Value;

/// Which direct-record family a live value's identity names (`Value::direct_*_index`).
pub(super) struct DirectFlags {
    pub(super) array: bool,
    pub(super) object: bool,
    pub(super) function: bool,
    pub(super) promise: bool,
    pub(super) await_state: bool,
    pub(super) iterator: bool,
    pub(super) collection: bool,
    pub(super) string: bool,
    pub(super) v128: bool,
    pub(super) environment: bool,
    pub(super) symbol: bool,
    pub(super) wasm_gc: bool,
}

impl DirectFlags {
    pub(super) fn of(identity: Value) -> Self {
        Self {
            array: identity.direct_array_index().is_some(),
            object: identity.direct_object_index().is_some(),
            function: identity.direct_function_index().is_some(),
            promise: identity.direct_promise_index().is_some(),
            await_state: identity.direct_await_index().is_some(),
            iterator: identity.direct_iterator_index().is_some(),
            collection: identity.direct_collection_index().is_some(),
            string: identity.direct_string_index().is_some(),
            v128: identity.direct_v128_index().is_some(),
            environment: identity.direct_environment_index().is_some(),
            symbol: identity.direct_symbol_index().is_some(),
            wasm_gc: identity.direct_wasm_gc_index().is_some(),
        }
    }

    /// The cell kinds that the first records of `live_cell_kind` name.
    pub(super) fn early_cell_kind(&self) -> Option<usize> {
        if self.wasm_gc {
            Some(CellKind::WasmGc as usize)
        } else if self.symbol {
            Some(CellKind::Symbol as usize)
        } else if self.environment {
            Some(CellKind::Environment as usize)
        } else if self.v128 {
            Some(CellKind::WasmV128 as usize)
        } else if self.string {
            Some(CellKind::String as usize)
        } else if self.iterator {
            Some(CellKind::Iterator as usize)
        } else {
            None
        }
    }

    /// The variant names that the first records of `live_cell_variant_name` name.
    pub(super) fn early_variant_name(&self) -> Option<&'static str> {
        if self.wasm_gc {
            Some("wasm_gc")
        } else if self.symbol {
            Some("symbol")
        } else if self.environment {
            Some("environment")
        } else if self.v128 {
            Some("wasm_v128")
        } else if self.object {
            Some("object")
        } else if self.array {
            Some("array")
        } else {
            None
        }
    }

    /// The variant names of the async and iterator records, which follow the early ones.
    pub(super) fn async_variant_name(&self) -> Option<&'static str> {
        if self.function {
            Some("function")
        } else if self.promise {
            Some("promise")
        } else if self.await_state {
            Some("await_state")
        } else if self.iterator {
            Some("iterator")
        } else {
            None
        }
    }
}
