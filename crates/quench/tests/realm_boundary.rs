//! The phase callback is process-wide, so exercise all scopes in one isolated executable.
#![cfg(all(feature = "source", feature = "wasm"))]
extern crate quench_layers;

use quench_runtime::{
    set_compile_phase_boundary, CompilePhase, Engine, EntryRuntime, ExecutionMode, Host,
    MemoryPolicy, NativeContext, RootedError, Runtime, Teardown,
};
use std::cell::Cell;

thread_local! {
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static INSTALLED: Cell<usize> = const { Cell::new(0) };
}

struct Observer;

impl Host for Observer {
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn initialize(_: &mut NativeContext<'_>) -> Result<(), RootedError> {
        assert!(PENDING.replace(false), "host initialized before builtins");
        INSTALLED.set(INSTALLED.get() + 1);
        Ok(())
    }
}

#[test]
fn each_realm_publishes_one_boundary_before_host_initialization() {
    set_compile_phase_boundary(|phase| {
        if phase == CompilePhase::BuiltinsReady {
            assert!(!PENDING.replace(true), "duplicate boundary");
        }
    });
    let script = Engine::specialize("", "empty.js").unwrap();
    let mut runtime = Runtime::new(Observer);
    runtime.execute(&script).unwrap();
    runtime.execute(&script).unwrap();
    let mode = ExecutionMode::Interpreted;
    let memory = MemoryPolicy::MemoryFirst;
    EntryRuntime::run_bare(Observer, script, mode, memory, Teardown::Free).unwrap();
    let module = quench_wasm::Engine::new()
        .compile_wat("(module)")
        .unwrap()
        .lower_shared_module()
        .unwrap();
    EntryRuntime::with_wasm_module(Observer, &module, mode, memory, Teardown::Free, |_, _| {
        Ok(())
    })
    .unwrap();
    assert_eq!(INSTALLED.get(), 4);
    assert!(!PENDING.get());
}
