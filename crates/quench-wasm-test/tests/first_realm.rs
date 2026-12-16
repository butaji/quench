//! A module owns its first realm only after successful linking.
extern crate quench_layers;

use quench_runtime::{
    EntryRuntime, ExecutionMode, Host, MemoryPolicy, NativeContext, RootedError, Teardown,
    WasmModule, WasmValue,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
struct Installs(Rc<Cell<usize>>);

impl Host for Installs {
    fn write_line(&mut self, _: &str) {}

    fn clock_millis(&mut self) -> f64 {
        0.0
    }

    fn initialize(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
        let count = &context.host_as::<Self>().0;
        count.set(count.get() + 1);
        Ok(())
    }
}

fn module(source: &str) -> WasmModule {
    let bytes = quench_wasm_test::text::encode(source).unwrap();
    quench_wasm::Engine::new()
        .compile_bytes(bytes.into(), quench_wasm::core_features())
        .unwrap()
        .lower_shared_module()
        .unwrap()
}

#[test]
fn first_entry_runs_start_once_per_instance_and_keeps_the_realm() {
    let code = module(
        r#"(module
            (global $n (mut i32) (i32.const 0))
            (func $init (global.set $n (i32.const 40)))
            (start $init)
            (func (export "next") (result i32)
                (global.set $n (i32.add (global.get $n) (i32.const 1)))
                (global.get $n)))"#,
    );
    let next = code.exports()[0].index;
    let host = Installs::default();
    EntryRuntime::with_wasm_module(
        host.clone(),
        &code,
        ExecutionMode::Interpreted,
        MemoryPolicy::MemoryFirst,
        Teardown::Free,
        |runtime, first| {
            let second = runtime.instantiate_wasm_module(&code)?;
            for (instance, want) in [(first, 41), (&second, 41), (first, 42)] {
                let got = runtime.invoke_wasm(instance, next, &[])?;
                assert!(matches!(got, Some(WasmValue::I32(value)) if value == want));
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(host.0.get(), 1);
    assert_eq!(Rc::strong_count(&host.0), 1);
}

#[test]
fn missing_import_fails_before_install_and_start_trap_fails_after() {
    for (source, installs) in [
        (r#"(module (import "env" "f" (func)))"#, 0),
        ("(module (func $trap unreachable) (start $trap))", 1),
    ] {
        let host = Installs::default();
        let result = EntryRuntime::with_wasm_module(
            host.clone(),
            &module(source),
            ExecutionMode::Interpreted,
            MemoryPolicy::MemoryFirst,
            Teardown::Free,
            |_, _| Ok(()),
        );
        assert!(result.is_err());
        assert_eq!(host.0.get(), installs);
        assert_eq!(Rc::strong_count(&host.0), 1);
    }
}
