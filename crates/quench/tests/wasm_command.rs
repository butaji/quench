//! A closed scalar export gets a process entry. Unsupported bindings must
//! refuse compilation, and a guest trap must skip the output continuation.
#![cfg(all(feature = "source", feature = "wasm", feature = "jit"))]
extern crate quench_layers;
use quench_runtime::vm::wasm::command::{Command as Guest, Process};
use quench_runtime::{ExecutionMode, Runtime, SystemHost, WasmInstance, WasmValue::I32};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/aot_compile.rs"]
mod aot_compile;

fn compile(name: &str, source: &str, admitted: bool) -> PathBuf {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm-command");
    std::fs::create_dir_all(&scratch).unwrap();
    let file = scratch.join(name).with_extension("wasm");
    let buffer = wast::parser::ParseBuffer::new(source).unwrap();
    let mut wat: wast::Wat<'_> = wast::parser::parse(&buffer).unwrap();
    std::fs::write(&file, wat.encode().unwrap()).unwrap();
    let image = file.with_extension("bin");
    if image.exists() {
        std::fs::remove_file(&image).unwrap();
    }
    let built = aot_compile::compile_experiment(&file, &image);
    assert_eq!(built.status.success(), admitted, "{name} {built:?}");
    assert_eq!(image.exists(), admitted);
    image
}

/// The same command staged over an interpreted instance and observed I/O.
struct Oracle<'a> {
    vm: &'a mut Runtime<SystemHost>,
    instance: &'a WasmInstance,
    index: u32,
    input: i32,
    output: Option<i32>,
}

impl Process for Oracle<'_> {
    type Int = i32;
    type Error = quench_runtime::JsError;

    fn argument(&mut self, index: u32) -> i32 {
        assert_eq!(index, 2);
        self.input
    }

    fn invoke(&mut self, input: i32) -> Result<i32, Self::Error> {
        let Some(I32(value)) = self
            .vm
            .invoke_wasm(self.instance, self.index, &[I32(input)])?
        else {
            panic!("wrong scalar result")
        };
        Ok(value)
    }

    fn line(&mut self, value: i32) {
        assert!(self.output.replace(value).is_none());
    }
}

fn check(image: &Path, input: i32, expected: Option<i32>) {
    let bytes = std::fs::read(image.with_extension("wasm")).unwrap();
    let module = quench_wasm::Engine::new()
        .compile(&bytes)
        .unwrap()
        .lower_shared_module_for(ExecutionMode::Interpreted)
        .unwrap();
    let mut vm = Runtime::new(SystemHost);
    vm.set_execution_mode(ExecutionMode::Interpreted);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let command = Guest::bind(module).unwrap();
    let mut oracle = Oracle {
        vm: &mut vm,
        instance: &instance,
        index: command.index(),
        input,
        output: None,
    };
    assert_eq!(command.run(&mut oracle).is_ok(), expected.is_some());
    assert_eq!(oracle.output, expected);
    assert!(vm.release_wasm(instance));

    let run = Command::new(image).arg(input.to_string()).output().unwrap();
    assert_eq!(
        run.status.code(),
        Some(i32::from(expected.is_none())),
        "{run:?}"
    );
    let text = expected.map(|n| format!("{n}\n")).unwrap_or_default();
    assert_eq!(run.stdout, text.as_bytes());
}

#[test]
fn private_memory_and_signed_result() {
    let image = compile(
        "private",
        include_str!("../../../quench-bench/primitives/cd/vector_untouched.wat"),
        true,
    );
    for n in [0_i32, 18000, 9, -9, i32::MIN, i32::MAX] {
        check(&image, n, Some(n.wrapping_add(1)));
    }
}

#[test]
fn traps_do_not_print_results() {
    let load = compile(
        "load",
        "(module (memory 1) (func (export \"get\") (param i32) (result i32) local.get 0 i32.load))",
        true,
    );
    check(&load, 65532, Some(0));
    check(&load, 65533, None);
    check(&load, -1, None);
    let div = compile(
        "div",
        "(module (func (export \"div\") (param i32) (result i32) i32.const 21 local.get 0 i32.div_s))",
        true,
    );
    check(&div, -3, Some(-7));
    check(&div, 0, None);
}

#[test]
fn open_or_unbounded_exports_are_refused() {
    compile(
        "import",
        "(module (import \"m\" \"f\" (func (param i32) (result i32))) (export \"f\" (func 0)))",
        false,
    );
    compile(
        "loop",
        "(module (func (export \"f\") (param i32) (result i32) loop br 0 end local.get 0))",
        false,
    );
    compile(
        "init",
        "(module (memory 1) (data (i32.const 0) \"a\") (func (export \"f\") (param i32) (result i32) local.get 0))",
        false,
    );
}
