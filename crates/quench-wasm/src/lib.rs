//! WebAssembly format: parse, validate and lower for the shared VM.
//!
//! This crate owns the binary and text formats. Quench's shared VM owns execution; the
//! spec-suite (WAST) harness lives in quench-wasm-test, so builds of quench do not
//! compile the harness host's copy of the VM.

mod decode;
mod error;
mod index;
mod interface;
pub use interface::{interface, Export, ExternKind, Import, Interface};
mod shared;
#[cfg(any(feature = "text", test))]
mod text;
pub use shared::decode_globals;

pub use decode::{
    core_features, features_for_path, inspect_binary, inspect_binary_with, js_api_features,
    validate_binary, Validated,
};
pub use error::{LoweringFailure, UnsupportedReason, ValidationRule, WasmError};

/// Wasm frontend. Compile is parse plus validate; it does not instantiate.
#[derive(Clone, Copy, Debug, Default)]
pub struct Engine;

impl Engine {
    pub fn new() -> Self {
        Self
    }
}

/// A parsed module, over its wire bytes, borrowed or owned. Only the validator constructs one,
/// so a `Validated<Module>` is the way to hold a module. Instantiation is not implemented in
/// this phase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module<'b> {
    bytes: std::borrow::Cow<'b, [u8]>,
}

impl Module<'_> {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    extern crate quench_layers;

    use super::Engine;

    #[test]
    fn validation_preserves_wire_storage() {
        let engine = Engine::new();
        let bytes = b"\0asm\x01\0\0\0";
        let borrowed = engine.compile(bytes).unwrap();
        assert_eq!(borrowed.bytes().as_ptr(), bytes.as_ptr());
        let owned = borrowed.into_owned();
        assert_eq!(owned.bytes(), bytes);
        assert_ne!(owned.bytes().as_ptr(), bytes.as_ptr());

        let encoded = engine.compile_wat("(module)").unwrap();
        assert_eq!(encoded.bytes(), bytes);
        let ptr = encoded.bytes().as_ptr();
        assert_eq!(encoded.into_owned().bytes().as_ptr(), ptr);
        assert!(matches!(
            engine.compile_wat("("),
            Err(super::WasmError::Text(_))
        ));
    }

    #[test]
    fn javascript_validation_accepts_threads_without_changing_the_core_profile() {
        let module = Engine::new()
            .compile_wat_with_features(
                "(module (memory 1 1 shared))",
                super::core_features() | wasmparser::WasmFeatures::THREADS,
            )
            .unwrap();
        assert!(super::validate_binary(module.bytes()));
        assert!(super::inspect_binary(module.bytes()).is_ok());
        assert!(super::inspect_binary_with(module.bytes(), super::core_features()).is_err());
        assert!(module.lower_shared_module().is_ok());
        assert!(!super::validate_binary(b"invalid module"));
    }

    #[test]
    fn compile_validates_without_instantiating() {
        let module = Engine::new()
            .compile_wat("(module (func (export \"add\") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add))")
            .expect("compile");
        assert!(module.bytes().starts_with(b"\0asm"));
    }

    #[test]
    fn compile_rejects_invalid() {
        let error = Engine::new()
            .compile_wat("(module (func (unreachable) (drop (local.get 0))))")
            .expect_err("invalid");
        assert!(matches!(error, super::WasmError::Validate(_)), "{error:?}");
    }
}
