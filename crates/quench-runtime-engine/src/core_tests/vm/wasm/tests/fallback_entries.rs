//! Wasm runtime tests: fallback entries.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;

/// The operator stream of a test function body: literal operators, read infallibly.
type OperatorStream = std::iter::Map<
    std::vec::IntoIter<Operator<'static>>,
    fn(Operator<'static>) -> Result<Operator<'static>, wasmparser::BinaryReaderError>,
>;

/// A function body with the given signature, locals and operators.
fn embedded_body(
    signature: quench_runtime::WasmSignature,
    locals: Vec<wasmparser::ValType>,
    operators: Vec<Operator<'static>>,
) -> quench_runtime::WasmFunctionBody<OperatorStream> {
    let read: fn(Operator<'static>) -> Result<Operator<'static>, wasmparser::BinaryReaderError> =
        Ok;
    quench_runtime::WasmFunctionBody {
        ty: quench_runtime::WasmCallableType::Embedded(signature),
        locals,
        operators: operators.into_iter().map(read),
    }
}

/// A `funcref` table of one entry, initialized to null.
fn null_funcref_table() -> quench_runtime::WasmTable {
    quench_runtime::WasmTable {
        ty: wasmparser::TableType {
            element_type: wasmparser::RefType::FUNCREF,
            table64: false,
            initial: 1,
            maximum: Some(1),
            shared: false,
        },
        initializer: quench_runtime::WasmReferenceInitializer::Null.into(),
    }
}

#[test]
fn compiled_wasm_unrolled_loop_runs_every_trip_count() {
    // A small program's innermost loop runs as copies of its body; every trip count,
    // a multiple of the copies or not, takes the same values as the loop once.
    let module = unrolled_loop_module();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    for trips in 0..13 {
        assert_eq!(
            vm.invoke_wasm(&instance, 0, &[quench_runtime::WasmValue::I32(trips)])
                .unwrap(),
            Some(quench_runtime::WasmValue::I32(trips * (trips - 1) / 2)),
            "{trips} trips"
        );
    }
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("compiled loop");
    assert_eq!(compiled.native_entries(0), Some(13));
}

fn unrolled_loop_module() -> quench_runtime::WasmModule {
    let signature = quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32],
        results: vec![quench_runtime::WasmType::I32],
    };
    let locals = vec![wasmparser::ValType::I32, wasmparser::ValType::I32];
    quench_runtime::Engine::lower_wasm_module_for(
        quench_runtime::ExecutionMode::Compiled,
        "compiled-wasm-unrolled-loop",
        [embedded_body(signature, locals, unrolled_loop_operators())],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    )
    .unwrap()
}

fn unrolled_loop_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::Block {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Eqz,
        Operator::BrIf { relative_depth: 0 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 2 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Add,
        Operator::LocalSet { local_index: 2 },
        Operator::LocalGet { local_index: 1 },
        Operator::I32Const { value: 1 },
        Operator::I32Add,
        Operator::LocalTee { local_index: 1 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32LtU,
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::End,
        Operator::LocalGet { local_index: 2 },
        Operator::End,
    ]
}

#[test]
fn compiled_wasm_fallback_caller_keeps_native_callee_entries() {
    quench_runtime::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.set(true));
    let module = fallback_caller_module();
    assert_fallback_caller_entries_without_root(&module);
    assert_fallback_caller_entries_under_root(&module);
}

/// Caller, interpreter-only callee and native leaf; the callee's call to the leaf
/// must still leave the fast lane.
fn fallback_caller_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_for(
        quench_runtime::ExecutionMode::Compiled,
        "compiled-wasm-fallback-caller",
        fallback_caller_bodies(),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[null_funcref_table()],
        &[],
        &[],
        &[],
    )
    .unwrap()
}

fn fallback_caller_bodies() -> [quench_runtime::WasmFunctionBody<OperatorStream>; 3] {
    [
        embedded_body(
            i32_result_signature(),
            vec![],
            vec![
                Operator::Call { function_index: 1 },
                Operator::I32Const { value: 0 },
                Operator::I32Add,
                Operator::End,
            ],
        ),
        embedded_body(
            i32_result_signature(),
            vec![],
            vec![
                // This helper is interpreter-only. Its call to the
                // compiled leaf must still leave the fast lane.
                Operator::TableSize { table: 0 },
                Operator::Call { function_index: 2 },
                Operator::I32Const { value: 0 },
                Operator::I32Add,
                Operator::End,
            ],
        ),
        embedded_body(
            quench_runtime::WasmSignature {
                params: vec![quench_runtime::WasmType::I32],
                results: vec![quench_runtime::WasmType::I32],
            },
            vec![],
            vec![
                Operator::LocalGet { local_index: 0 },
                Operator::I32Const { value: 1 },
                Operator::I32Add,
                Operator::End,
            ],
        ),
    ]
}

fn assert_fallback_caller_entries_without_root(module: &quench_runtime::WasmModule) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 0, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(2))
    );

    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("compiled callee");
    assert_eq!(compiled.native_entries(0), None);
    assert_eq!(compiled.native_entries(1), None);
    assert_eq!(compiled.native_entries(2), Some(1));
}

/// A selected native root can keep a known call to an unsupported function as a VM
/// boundary; that interpreter frame can still enter a native leaf through the normal
/// dispatcher.
fn assert_fallback_caller_entries_under_root(module: &quench_runtime::WasmModule) {
    let mut root_vm = Vm::new(quench_runtime::SystemHost);
    root_vm
        .program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    root_vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let root_instance = root_vm.instantiate_wasm_module(module).unwrap();
    let root_environment = root_vm.root_value(root_instance.environment).unwrap();
    let root_program = root_vm
        .programs
        .find_shared(&module.program)
        .expect("registered root-closure Wasm program");
    assert!(root_vm.install_compiled_root_for_test(root_program, root_environment, 0));
    assert_eq!(
        root_vm.invoke_wasm(&root_instance, 0, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(2))
    );
    let root_compiled = root_vm
        .programs
        .compiled(root_program)
        .flatten()
        .expect("root closure installed");
    assert_eq!(root_compiled.native_entries(0), Some(1));
    assert_eq!(root_compiled.native_entries(1), None);
    assert_eq!(root_compiled.native_entries(2), Some(1));
}

#[test]
fn compiled_wasm_known_fallback_offsets_defined_index_by_import_count() {
    quench_runtime::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.set(true));
    let owner = known_fallback_owner();
    let module = known_fallback_module();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner_instance = vm.instantiate_wasm_module(&owner.module).unwrap();
    let owner_function = vm.wasm_function(&owner_instance, 0).unwrap();
    let owner_function_root = vm.root(owner_function);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[owner_function_root])
        .unwrap();
    let environment = vm.root_value(instance.environment).unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered imported Wasm program");
    assert!(vm.install_compiled_root_for_test(program, environment, 0));

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42))
    );
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("root closure installed");
    assert_eq!(compiled.native_entries(0), Some(1));
    assert_eq!(compiled.native_entries(1), None);
    assert_eq!(compiled.native_entries(2), Some(1));
}

/// The imported function's owner module: one exported function returning 99.
fn known_fallback_owner() -> quench_runtime::WasmI32Function {
    quench_runtime::Engine::lower_wasm_i32_module(
        "compiled-wasm-fallback-import-owner",
        0,
        [(
            0,
            0,
            true,
            vec![Operator::I32Const { value: 99 }, Operator::End],
        )]
        .into_iter()
        .map(|(params, locals, result, ops)| (params, locals, result, ops.into_iter().map(Ok))),
    )
    .unwrap()
}

/// The importing module. Its defined functions reach the imported function and a
/// native leaf through absolute indices (the import occupies index zero).
fn known_fallback_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_for(
        quench_runtime::ExecutionMode::Compiled,
        "compiled-wasm-known-fallback-index",
        known_fallback_bodies(),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[null_funcref_table()],
        &[],
        &[owner_import()],
        &[],
    )
    .unwrap()
}

fn known_fallback_bodies() -> [quench_runtime::WasmFunctionBody<OperatorStream>; 3] {
    [
        embedded_body(
            i32_result_signature(),
            vec![],
            // The imported function occupies absolute index zero, so
            // defined function one is absolute index two/local index
            // one in this residual program.
            vec![Operator::Call { function_index: 2 }, Operator::End],
        ),
        embedded_body(
            i32_result_signature(),
            vec![],
            // TableSize remains interpreter-only. Its known call to
            // the native leaf must survive the fallback boundary.
            vec![
                Operator::TableSize { table: 0 },
                Operator::Drop,
                Operator::Call { function_index: 3 },
                Operator::End,
            ],
        ),
        embedded_body(
            i32_result_signature(),
            vec![],
            vec![Operator::I32Const { value: 42 }, Operator::End],
        ),
    ]
}

fn owner_import() -> quench_runtime::WasmFunctionImport {
    quench_runtime::WasmFunctionImport {
        exact: false,
        ty: quench_runtime::WasmCallableType::Embedded(i32_result_signature()),
        name: quench_runtime::WasmImportName {
            index: 0,
            module: "owner".into(),
            name: "get".into(),
        },
    }
}
