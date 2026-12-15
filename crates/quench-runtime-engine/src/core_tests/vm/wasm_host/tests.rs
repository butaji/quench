use super::*;
use crate::ext_traits::*;
use quench_runtime::{
    Engine, RootId, WasmFunctionBody, WasmFunctionImport, WasmHostFunctionId, WasmImportName,
    WasmType,
};
use wasmparser::Operator;
mod emscripten_memcpy;
mod js_imports;

fn compiled_js_import_module(name: &str, signature: WasmSignature) -> quench_runtime::WasmModule {
    Engine::lower_wasm_module_with_imports(
        name,
        [WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(WasmSignature {
                params: vec![],
                results: vec![WasmType::I32],
            }),
            locals: vec![],
            operators: [
                Operator::I32Const { value: 7 },
                Operator::I32Const { value: 11 },
                Operator::I32Const { value: 13 },
                Operator::Call { function_index: 0 },
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(signature),
            name: WasmImportName {
                index: 0,
                module: "env".into(),
                name: "jsImport".into(),
            },
        }],
    )
    .unwrap()
}

/// The calls of the memcpy caller: copy through the import, then load word 0 and drop it.
fn memcpy_caller_operators() -> [Operator<'static>; 8] {
    let memarg = wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset: 0,
        memory: 0,
    };
    [
        Operator::LocalGet { local_index: 0 },
        Operator::LocalGet { local_index: 1 },
        Operator::LocalGet { local_index: 2 },
        Operator::Call { function_index: 0 },
        Operator::I32Const { value: 0 },
        Operator::I32Load { memarg },
        Operator::Drop,
        Operator::End,
    ]
}

/// The imported memory `env.memory`, one page growable to two.
fn imported_memory() -> quench_runtime::WasmMemory {
    quench_runtime::WasmMemory {
        ty: wasmparser::MemoryType {
            initial: 1,
            maximum: Some(2),
            memory64: false,
            shared: false,
            page_size_log2: None,
        },
        import: Some(WasmImportName {
            index: 1,
            module: "env".into(),
            name: "memory".into(),
        }),
    }
}

/// The imported `env._emscripten_memcpy_js` with `signature`.
fn memcpy_import(signature: WasmSignature) -> WasmFunctionImport {
    WasmFunctionImport {
        exact: false,
        ty: quench_runtime::WasmCallableType::Embedded(signature),
        name: WasmImportName {
            index: 0,
            module: "env".into(),
            name: "_emscripten_memcpy_js".into(),
        },
    }
}

fn compiled_emscripten_memcpy_memory_module(
    name: &str,
    import_results: Vec<WasmType>,
) -> quench_runtime::WasmModule {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: import_results,
    };
    Engine::lower_wasm_module_with_imports(
        name,
        [WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            locals: vec![],
            operators: memcpy_caller_operators().into_iter().map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[imported_memory()],
        &[],
        &[],
        &[],
        &[memcpy_import(signature)],
    )
    .unwrap()
}

fn memcpy_reference(mut bytes: Vec<u8>, dest: i32, src: i32, num: i32) -> Vec<u8> {
    let length = bytes.len();
    let target = quench_runtime::units::relative_index(f64::from(dest), length);
    let start = quench_runtime::units::relative_index(f64::from(src), length);
    let end = quench_runtime::units::relative_index(f64::from(src) + f64::from(num), length);
    let count = end.saturating_sub(start).min(length - target);
    bytes.copy_within(start..start + count, target);
    bytes
}

fn reset_test_memory(vm: &mut Vm, memory: Value) -> Vec<u8> {
    let Some(Cell::WasmMemory { bytes, .. }) = vm.heap.get(memory) else {
        panic!("test memory binding should be a Wasm memory")
    };
    let mut bytes = bytes.lock();
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = index as u8;
    }
    bytes.to_vec()
}

fn read_test_memory(vm: &Vm, memory: Value) -> Vec<u8> {
    vm.wasm_memory_bytes(memory).unwrap().to_vec()
}

#[derive(Default)]
enum Reply {
    #[default]
    Echo,
    StaleReference,
    WrongType,
    NullReference,
    WrongArity,
    Error,
}
#[derive(Default)]
struct EchoHost {
    reply: Reply,
    expired: Option<RootId>,
    expired_gc: Option<RootId>,
}
impl Host for EchoHost {
    // Its tests exercise no lane behaviour (`HostProfile::runs_lane`).
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile {
            runs_lane: false,
            ..quench_runtime::HostProfile::standard()
        }
    }
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn call_wasm(
        &mut self,
        _: WasmHostFunctionId,
        args: &[WasmHostValue],
    ) -> Result<Vec<WasmHostValue>, String> {
        let mut values = args.to_vec();
        match self.reply {
            Reply::Echo => {
                let WasmHostValue::ExternRef(root) = args[0] else {
                    panic!()
                };
                self.expired = root;
                let WasmHostValue::GcRef(root) = args[args.len() - 1] else {
                    panic!()
                };
                self.expired_gc = root;
            }
            Reply::StaleReference => values[0] = WasmHostValue::ExternRef(self.expired),
            Reply::WrongType => values[0] = WasmHostValue::FuncRef(None),
            Reply::NullReference => values[0] = WasmHostValue::ExternRef(None),
            Reply::WrongArity => {
                values.pop();
            }
            Reply::Error => return Err("embedding rejected operation".into()),
        }
        Ok(values)
    }
}
