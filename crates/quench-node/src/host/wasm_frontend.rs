//! The Node host's WebAssembly frontend, installed on a host whose program can reach
//! `WebAssembly` and left out of one that cannot: the functions live in this module, so a host
//! that never names them links no decoder.

use quench_runtime::{ExecutionMode, WasmModule};

/// The frontend an image's catalog installs when its program reads `WebAssembly`.
pub const FRONTEND: quench_runtime::WasmFrontend =
    quench_runtime::WasmFrontend { validate, compile };

/// Validate a binary without producing executable code.
pub(crate) fn validate(bytes: &[u8], _mode: ExecutionMode) -> bool {
    quench_wasm::validate_binary(bytes)
}

/// Decode, validate and lower a binary for `mode`.
pub(crate) fn compile(bytes: &[u8], mode: ExecutionMode) -> Result<WasmModule, String> {
    quench_wasm::Engine::new()
        .compile(bytes)
        .and_then(|module| module.lower_shared_module_for(mode))
        .map_err(|error| error.to_string())
}
