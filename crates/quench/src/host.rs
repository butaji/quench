//! Canonical Node host backed by the shared runtime.

pub(crate) mod compile_cache;
pub(crate) mod hmr;
pub(crate) mod node_host;
pub mod pollers;
pub mod process_start;
pub(crate) mod real_path;
pub mod resident_pages;
pub(crate) mod shared_vm;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod start_text;
pub mod startup_image;
pub(crate) mod startup_snapshot;
pub(crate) mod ts_checker;
pub mod wasm_frontend;

pub(crate) use crate::shared_run::EntryGoal;
#[cfg(feature = "native-execution")]
pub use node_host::NativeProgramResolver;
pub use node_host::{
    HostCapabilities, HostPoller, HostPollers, NodeHost, NodeOutputSink, unlinked_operation,
};
pub(crate) use node_host::{SharedNodeState, Teardown};
pub use shared_vm::{
    OPERATION_CALLBACK_PATHS, OPERATION_CALLBACKS, enable_dynamic_source, enable_wasm,
};
