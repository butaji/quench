//! Wasm frontend entry points and feature profiles.

use std::borrow::Cow;
use std::path::Path;

use wasmparser::WasmFeatures;

use crate::{Engine, Module, WasmError};

mod validation;
pub use validation::{inspect_binary, inspect_binary_with, validate_binary, Validated};

impl Engine {
    /// Parse and validate binary Wasm with the JavaScript API's features. Does not instantiate.
    /// The module borrows `bytes`: lowering reads them in place, so a compile holds no second
    /// copy of the wire bytes beside its caller's (dotnet-aot-wasm: 7.8 MB).
    pub fn compile<'b>(&self, bytes: &'b [u8]) -> Result<Validated<Module<'b>>, WasmError> {
        self.compile_with_features(bytes, js_api_features())
    }

    /// Parse and validate binary Wasm under `features`. Does not instantiate.
    pub fn compile_with_features<'b>(
        &self,
        bytes: &'b [u8],
        features: WasmFeatures,
    ) -> Result<Validated<Module<'b>>, WasmError> {
        self.compile_bytes(Cow::Borrowed(bytes), features)
    }
}

#[cfg(any(feature = "text", test))]
impl Engine {
    pub fn compile_wat(&self, source: &str) -> Result<Validated<Module<'static>>, WasmError> {
        self.compile_wat_with_features(source, core_features())
    }

    pub fn compile_wat_with_features(
        &self,
        source: &str,
        features: WasmFeatures,
    ) -> Result<Validated<Module<'static>>, WasmError> {
        let bytes = crate::text::encode(source).map_err(WasmError::Text)?;
        self.compile_bytes(Cow::Owned(bytes), features)
    }
}

/// Wasm 3.0 core minus extra proposals the amalgamated suite tests *without*.
///
/// `WasmFeatures::all()` / `WASM3` with threads+stack-switching+descriptors
/// enabled makes modules the suite marks invalid validate successfully.
pub fn core_features() -> WasmFeatures {
    WasmFeatures::WASM2
        | WasmFeatures::GC
        | WasmFeatures::TAIL_CALL
        | WasmFeatures::EXTENDED_CONST
        | WasmFeatures::FUNCTION_REFERENCES
        | WasmFeatures::MULTI_MEMORY
        | WasmFeatures::RELAXED_SIMD
        | WasmFeatures::EXCEPTIONS
        | WasmFeatures::MEMORY64
}

/// What the JavaScript API (`WebAssembly.validate`, `compile`, `Module`) accepts: the core set
/// plus threads and the legacy exception-handling proposal (`try`, `catch`, `catch_all`, `delegate`,
/// `rethrow`), which V8 and JavaScriptCore still ship and toolchains such as .NET's still
/// emit (Node v26.10.0 validates such a module). The official suite tests core without it.
pub fn js_api_features() -> WasmFeatures {
    core_features() | WasmFeatures::LEGACY_EXCEPTIONS | WasmFeatures::THREADS
}

/// The proposal directory a spec-suite path names, as the suite's features need it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proposal {
    Threads,
    CustomPageSizes,
    CustomDescriptors,
    WideArithmetic,
    /// Any other proposal, which the core features cover.
    Other,
}

/// Features the official suite uses for a `.wast` path.
pub fn features_for_path(path: impl AsRef<Path>) -> WasmFeatures {
    let path = path.as_ref();
    let text = path.to_string_lossy().replace('\\', "/");
    match proposal_from_path(&text) {
        Some(Proposal::Threads) => (WasmFeatures::WASM2 | WasmFeatures::THREADS)
            .difference(WasmFeatures::REFERENCE_TYPES)
            .difference(WasmFeatures::MULTI_MEMORY),
        Some(Proposal::CustomPageSizes) => {
            core_features() | WasmFeatures::CUSTOM_PAGE_SIZES | WasmFeatures::MEMORY64
        }
        Some(Proposal::CustomDescriptors) => core_features() | WasmFeatures::CUSTOM_DESCRIPTORS,
        Some(Proposal::WideArithmetic) => core_features() | WasmFeatures::WIDE_ARITHMETIC,
        Some(Proposal::Other) => core_features(),
        None if text.contains("/legacy/") => core_features() | WasmFeatures::LEGACY_EXCEPTIONS,
        None => core_features(),
    }
}

/// The proposal named by the directory after the first `proposals` component of `path`.
fn proposal_from_path(path: &str) -> Option<Proposal> {
    let mut parts = path.split('/');
    while let Some(part) = parts.next() {
        if part == "proposals" {
            return Some(match parts.next()? {
                "threads" => Proposal::Threads,
                "custom-page-sizes" => Proposal::CustomPageSizes,
                "custom-descriptors" => Proposal::CustomDescriptors,
                "wide-arithmetic" => Proposal::WideArithmetic,
                _ => Proposal::Other,
            });
        }
    }
    None
}
