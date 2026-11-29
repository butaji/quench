//! Canonical Node host backed by the shared runtime.

pub(crate) mod compile_cache;
pub(crate) mod hmr;
pub(crate) mod node_host;
pub(crate) mod real_path;
pub mod process_start;
pub mod resident_pages;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod start_text;
pub(crate) mod shared_vm;
pub(crate) mod ts_checker;
pub(crate) mod startup_snapshot;
pub mod startup_image;
pub mod wasm_frontend;
pub mod pollers;

pub(crate) use crate::shared_run::EntryGoal;
pub(crate) use node_host::{SharedNodeState, Teardown};
pub use node_host::{unlinked_operation, HostCapabilities, HostPoller, HostPollers, NodeHost, NodeOutputSink};
pub use shared_vm::{enable_dynamic_source, enable_wasm, OPERATION_CALLBACKS, OPERATION_CALLBACK_PATHS};
#[cfg(feature = "native-execution")]
pub use node_host::NativeProgramResolver;

