//! The runtime's tests that run programs through the engine's tiers, moved here from quench-runtime so its library test builds without the engine.
// What the moved tests' crate root gave them: the runtime's public items.
pub(crate) use quench_runtime::*;
mod api;
mod compile;
mod vm;
mod cross_program_call_tests;
mod eval_name_scope_tests;
mod host_stack_tests;
mod string_parts_tests;
mod subset_scope_tests;
mod subset_tests;
