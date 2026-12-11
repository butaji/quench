use super::tests::TestHost;
use super::*;
use quench_runtime::{Runtime, WasmTrap};
mod bytecode_interpreter;
mod control_dispatch;
mod memory_access;

fn lower(body: &str) -> WasmI32Function {
    crate::Engine::new()
        .compile_wat(body)
        .unwrap()
        .lower_shared_i32("f")
        .unwrap()
}
