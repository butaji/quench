//! `quench-node-test` owns the Node.js test runner: discovery,
//! composition, execution, and completion classification.
//!
//! This crate depends on `quench` (the host). It is
//! forbidden from modifying the upstream fixture tree, from
//! rewriting Node harness behavior, and from designing the
//! Node API surface. The host is forbidden from knowing about
//! this crate, the runner, the fixtures, or Node test policy.
//!
//! Keep runner policy separate from the Node host and runtime semantics.

pub mod case_process;
pub mod compat_cli;
mod fixture_metadata;
pub mod inventory;
pub(crate) mod node_observations;
pub mod parallel_profile;
pub mod shared_runner;
/// The workspace's FNV-1a (`quench-runtime/src/fnv.rs`, included whole as a module).
#[path = "../../quench-runtime/src/fnv.rs"]
pub mod fnv;
pub mod stages;

pub use stages::{list_stages, resolve_stages, NodeStage, ResolvedStage};
