//! Thin executable/AOT facade backed by `quench-node` and the runtime layers.

#[cfg(feature = "native-execution")]
pub use quench_aot::{aot, linked_module_assets, linked_native_sources, linked_source_pool};
pub mod shared_run;

pub use quench_layers::engine::install_all_lane_rows;
pub use quench_node::{
    CASE_RESULT_ENV, EntryGoal, NodeHost, NodeOutputSink, host, install_process_start, modules,
};

/// On unix, every binary that links this host (the CLI and the Node test runners alike)
/// allocates through Quench's size-classed small-object allocator, which serves small requests
/// only once the process's memory policy asks for it (`shared_run::select_memory_policy`);
/// until then, and under the memory-first policy, every request goes to the system allocator.
#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

#[cfg(feature = "native-execution")]
pub const NATIVE_SUPPORT_IS_EXECUTION_ONLY: bool = quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY;

// Links the runtime layer crates (quench-layers).
extern crate quench_layers;
