//! A snapshot retains closures while the host supplies the main function table.
extern crate quench_layers;

use quench_runtime::{Engine, ExecutionMode, Runtime, SystemHost};
use std::rc::Rc;

fn saved(source: &str) -> Vec<u8> {
    let program = Engine::specialize(source, "save.js").unwrap();
    let mut runtime = Runtime::new(SystemHost);
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.execute(&program).unwrap();
    runtime.snapshot_at_rest(&program, |_, _| Ok(())).unwrap()
}

#[test]
fn missing_main_body_is_rejected_before_host_restore() {
    let bytes = saved("globalThis.saved = () => 42;");
    let entry = Engine::specialize("saved();", "new.js").unwrap();
    let mut runtime = Runtime::new(SystemHost);
    let result = runtime.restore_snapshot(Rc::new(bytes), &entry, |_, _| {
        panic!("host received a realm with an absent main function")
    });
    let error = result.err().expect("missing function was accepted");
    assert!(error.0.contains("missing main function"), "{error:?}");
}

#[test]
fn closure_from_a_stored_program_keeps_its_own_function_table() {
    let bytes = saved("globalThis.saved = (0, eval)('() => 42');");
    let entry = Engine::specialize("if (saved() !== 42) throw Error('body');", "new.js").unwrap();
    let mut runtime = Runtime::new(SystemHost);
    let entry = runtime
        .restore_snapshot(Rc::new(bytes), &entry, |_, _| Ok(()))
        .unwrap();
    runtime.execute_restored(&entry).unwrap();
}
