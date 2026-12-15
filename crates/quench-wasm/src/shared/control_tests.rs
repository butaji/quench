use quench_runtime::test_host::TestHost;
use super::*;
use quench_runtime::{ExecutionMode, Runtime, WasmInstance, WasmTrap};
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

/// Compiles `wat` and calls `check` once per execution mode, with a fresh runtime whose
/// module was lowered for that mode and its instance.
fn for_each_mode(
    wat: &str,
    mut check: impl FnMut(ExecutionMode, &mut Runtime<TestHost>, &WasmInstance),
) {
    let engine = crate::Engine::new().compile_wat(wat).unwrap();
    for mode in [ExecutionMode::Interpreted, ExecutionMode::Compiled] {
        let module = engine.lower_shared_module_for(mode).unwrap();
        let mut runtime = Runtime::new(TestHost::default());
        runtime.set_execution_mode(mode);
        let instance = runtime.instantiate_wasm_module(&module).unwrap();
        check(mode, &mut runtime, &instance);
    }
}
