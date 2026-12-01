use quench::aot::SourceManifest;
use quench_layers::engine::{emit_native_module, lower_native_js_module};
use quench_runtime::{HostScriptOptions, NativeJsCompiler, NativeSourceKey};
use std::path::Path;
#[path = "aot_bootstrap/support.rs"]
mod support;
use support::*;

#[path = "aot_bootstrap/compile_frameworks.rs"]
mod compile_frameworks;
#[path = "aot_bootstrap/literal_and_captured_qualifications.rs"]
mod literal_and_captured_qualifications;
#[path = "aot_bootstrap/runtime_loaded_node_api.rs"]
mod runtime_loaded_node_api;
use compile_frameworks::*;
use literal_and_captured_qualifications::*;
use runtime_loaded_node_api::*;

#[path = "aot_bootstrap/bootstrap_images.rs"]
mod bootstrap_images;
#[path = "aot_bootstrap/captured_references.rs"]
mod captured_references;
#[path = "aot_bootstrap/commonjs_sources.rs"]
mod commonjs_sources;
#[path = "aot_bootstrap/dynamic_import_scope.rs"]
mod dynamic_import_scope;
#[path = "aot_bootstrap/execution_only_pinned.rs"]
mod execution_only_pinned;
#[path = "aot_bootstrap/filesystem_namespace.rs"]
mod filesystem_namespace;
#[path = "aot_bootstrap/filesystem_watch.rs"]
mod filesystem_watch;
#[path = "aot_bootstrap/framework_html_responses.rs"]
mod framework_html_responses;
#[path = "aot_bootstrap/framework_images.rs"]
mod framework_images;
#[path = "aot_bootstrap/literal_function_constructors.rs"]
mod literal_function_constructors;
#[path = "aot_bootstrap/loader_aliases.rs"]
mod loader_aliases;
#[path = "aot_bootstrap/native_capabilities.rs"]
mod native_capabilities;
#[path = "aot_bootstrap/process_and_streams.rs"]
mod process_and_streams;
#[path = "aot_bootstrap/static_esm_graph.rs"]
mod static_esm_graph;
#[path = "aot_bootstrap/typescript_esm.rs"]
mod typescript_esm;
#[path = "aot_bootstrap/wasm_modules.rs"]
mod wasm_modules;
