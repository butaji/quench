use super::*;
use super::tests::TestHost;
use quench_runtime::{Runtime, WasmTrap};
mod control_dispatch;
mod bytecode_interpreter;
mod memory_access;


fn lower(body: &str) -> WasmI32Function {
    crate::Engine::new()
        .compile_wat(body)
        .unwrap()
        .lower_shared_i32("f")
        .unwrap()
}
