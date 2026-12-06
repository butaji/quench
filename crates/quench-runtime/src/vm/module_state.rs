//! The VM's module and WebAssembly JS API state (`ModuleState`).

use super::*;

/// Module resolutions, module functions and the WebAssembly JS API state.
#[quench_macros::test_visible]
#[derive(Default)]
pub struct ModuleState {
    /// The module the host resolved each (referrer, specifier) of a static request to since
    /// the last collection (`Vm::resolve_module_request`). The graph's passes (collection,
    /// pending dependencies, instantiation, evaluation) resolve each request again, and each
    /// resolution read the file and its package scope anew: 3,824 resolutions of 863
    /// requests, 19% of the date-fns npm scenario. A host must load the same module for the
    /// same (referrer, specifier) each time (ECMA-262 HostLoadImportedModule), as Node's
    /// module map does; a collection drops the sources held here.
    pub(super) resolved_requests:
        rustc_hash::FxHashMap<(String, String), crate::host::ModuleSource>,
    /// The name of the module each (referrer, specifier) resolved to, kept across collections
    /// (`Vm::resolved_module_name`): binding a loaded module's imports needs only its record's
    /// name, and resolving it again after a collection read its file anew. typescript.js
    /// (9 MB) imported from an ES module was read and wrapped again at the run's peak.
    pub(super) resolved_names: rustc_hash::FxHashMap<(String, String), String>,
    /// The hoisted function declarations of each module instance, by function id (`ModuleFunctions`).
    pub(super) functions: function_cache::ModuleFunctions,
    /// The JavaScript wrapper of each exported Wasm closure, so every export of one
    /// function is one object. Weak: a wrapper nothing holds is made again on demand.
    pub(super) wasm_exported_functions: FxHashMap<Value, WeakHandle>,
    pub(super) wasm_js: wasm_js::WasmJsIntrinsics,
    pub(super) deferred_dependency_batch: bool,
}
