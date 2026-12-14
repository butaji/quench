//! The script host and the `spectest` resources every wast module may import.

use quench_runtime::{Host, Runtime, WasmHostFunctionId, WasmHostValue, WasmType};
use quench_wasm::Module;
use wasmparser::WasmFeatures;

pub(super) const SPECTEST_FUNCTIONS: &[(&str, &[WasmType])] = &[
    ("print", &[]),
    ("print_i32", &[WasmType::I32]),
    ("print_i64", &[WasmType::I64]),
    ("print_f32", &[WasmType::F32]),
    ("print_f64", &[WasmType::F64]),
    ("print_i32_f32", &[WasmType::I32, WasmType::F32]),
    ("print_f64_f64", &[WasmType::F64, WasmType::F64]),
];

pub(super) struct ScriptHost;
impl Host for ScriptHost {
    fn write_line(&mut self, text: &str) {
        println!("{text}");
    }
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn call_wasm(
        &mut self,
        id: WasmHostFunctionId,
        args: &[WasmHostValue],
    ) -> Result<Vec<WasmHostValue>, String> {
        let (name, _) = SPECTEST_FUNCTIONS
            .get(id.0 as usize)
            .ok_or("unknown spectest host function")?;
        let arguments = args
            .iter()
            .map(|value| match value {
                WasmHostValue::I32(value) => Ok(value.to_string()),
                WasmHostValue::I64(value) => Ok(value.to_string()),
                WasmHostValue::F32(bits) => Ok(f32::from_bits(*bits).to_string()),
                WasmHostValue::F64(bits) => Ok(f64::from_bits(*bits).to_string()),
                _ => Err("spectest print expects numeric arguments"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.write_line(&format!("{name}({})", arguments.join(", ")));
        Ok(vec![])
    }
}

// Standard core testsuite host table contract; this is fixture setup only.
const SPECTEST_INTEGER_GLOBAL: i64 = 666;
const SPECTEST_FLOAT_GLOBAL: f64 = 666.6;
const SPECTEST_MEMORY_MIN: u32 = 1;
const SPECTEST_MEMORY_MAX: u32 = 2;
const SPECTEST_TABLE_MIN: u32 = 10;
const SPECTEST_TABLE_MAX: u32 = 20;

/// The environment variable through which the spec runner passes its mode to
/// its per-file workers.
pub const EXECUTION_MODE_VARIABLE: &str = "QUENCH_EXECUTION_MODE";

/// The execution mode `name` selects, as `execution_mode_name` spells it: `no-jit`, a JIT tier alone
/// (`b-jit`, `u-jit`, `q-jit`), `jit` (every tier) or `aot`; the tier choice becomes the process's.
pub fn mode_named(name: &str) -> Option<quench_runtime::ExecutionMode> {
    use quench_runtime::{DepthCap, jit_mode};
    if name == "aot" {
        return Some(quench_runtime::ExecutionMode::NativeOnly);
    }
    let jit = jit_mode::FLAGGED
        .iter()
        .map(|(mode, _)| *mode)
        .chain([DepthCap::default()])
        .find(|mode| jit_mode::name(*mode) == name)?;
    jit_mode::set_process(jit);
    Some(jit_mode::execution_mode(jit))
}

/// The host resources every wast module may import (the `spectest` module): both memory kinds, tables and globals.
pub(super) fn spectest_module() -> Module<'static> {
    let source = format!(
        "(module (table (export \"table\") {SPECTEST_TABLE_MIN} {SPECTEST_TABLE_MAX} funcref) (table (export \"table64\") i64 {SPECTEST_TABLE_MIN} {SPECTEST_TABLE_MAX} funcref) (memory (export \"memory\") {SPECTEST_MEMORY_MIN} {SPECTEST_MEMORY_MAX}) (memory (export \"shared_memory\") {SPECTEST_MEMORY_MIN} {SPECTEST_MEMORY_MAX} shared) (global (export \"global_i32\") i32 (i32.const {SPECTEST_INTEGER_GLOBAL})) (global (export \"global_i64\") i64 (i64.const {SPECTEST_INTEGER_GLOBAL})) (global (export \"global_f32\") f32 (f32.const {SPECTEST_FLOAT_GLOBAL})) (global (export \"global_f64\") f64 (f64.const {SPECTEST_FLOAT_GLOBAL})))"
    );
    let buffer = wast::parser::ParseBuffer::new(&source).expect("static spectest resource text");
    let mut wat: wast::Wat<'_> =
        wast::parser::parse(&buffer).expect("static spectest resource module");
    let bytes = wat.encode().expect("static spectest resource encoding");
    // Host resources include both memory kinds. This fixture's features do
    // not broaden the independently validated feature set of guest modules.
    assert_eq!(
        quench_wasm::inspect_binary_with(
            &bytes,
            quench_wasm::core_features() | WasmFeatures::THREADS
        ),
        quench_wasm::ModuleStatus::Valid
    );
    Module::from_validated(bytes)
}

/// Configures `runtime` for the execution mode the spec runner selects for its workers.
pub(super) fn configure_execution_mode(runtime: &mut Runtime<ScriptHost>) {
    let mode = std::env::var(EXECUTION_MODE_VARIABLE)
        .ok()
        .and_then(|name| mode_named(&name));
    if let Some(mode) = mode.filter(|mode| *mode != quench_runtime::ExecutionMode::Interpreted) {
        runtime.set_execution_mode(mode);
        // Every module's compiled code, not only its hot roots: a conformance run.
        runtime.compile_wasm_eagerly();
    }
}
