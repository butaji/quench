//! Compile closed programs against the engine API. Only the final host
//! links the generated stencil tables, which are not compiler inputs.

pub mod aot;

use quench_node::{NodeHost, host, modules, shared_run};
use quench_runtime_engine::api as engine;

pub const IMAGE_RUNNER: shared_run::ImageRunner = aot::run_image;

#[cfg(test)]
extern crate quench_layers;
