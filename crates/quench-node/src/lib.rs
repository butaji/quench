//! Node API host backed by the canonical shared Quench runtime.
//!
//! The host boundary owns Node policy and API behavior. JavaScript semantics
//! and execution belong to the shared runtime.

#[cfg(test)]
extern crate quench_layers;

mod allocator_policy;
pub(crate) mod handle_table;
pub mod host;
mod io_transient;
#[cfg(feature = "native-execution")]
pub mod module_assets;
pub mod modules;
pub mod shared_run;

pub use host::{NodeHost, NodeOutputSink};
pub use shared_run::EntryGoal;

/// The environment variable naming the file a `quench-node-test` case process writes its result to.
pub const CASE_RESULT_ENV: &str = "QUENCH_NODE_TEST_CASE_RESULT";
