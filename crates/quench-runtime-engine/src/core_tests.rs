//! The runtime's tests that run programs through the engine's tiers, moved here from quench-runtime so its library test builds without the engine.
// What the moved tests' crate root gave them: the runtime's public items.
#[allow(unused_imports)]
pub(crate) use quench_runtime::*;
mod api;
mod compile;
mod staged_effects;
mod vm;
