//! The runtime's `vm::generator`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::generator::*;
mod arguments_tests;
mod async_await_tests;
mod eval_tests;
mod hidden_name_tests;
mod iteration_environment_tests;
mod job_shape_tests;
mod native_step_tests;
mod root_tests;
mod window_raise_tests;
mod window_steps;
mod with_scope_tests;
