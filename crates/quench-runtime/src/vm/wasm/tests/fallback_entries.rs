//! Wasm runtime tests: fallback entries.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;

#[test]
fn compiled_wasm_unrolled_loop_runs_every_trip_count() {
    // A small program's innermost loop runs as copies of its body; every trip count,
    // a multiple of the copies or not, takes the same values as the loop once.
    let module = unrolled_loop_module();
    let mut vm = Vm::new(crate::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    for trips in 0..13 {
        assert_eq!(
            vm.invoke_wasm(&instance, 0, &[crate::WasmValue::I32(trips)])
                .unwrap(),
            Some(crate::WasmValue::I32(trips * (trips - 1) / 2)),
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

fn unrolled_loop_module() -> crate::WasmModule {
    let signature = crate::WasmSignature {
        params: vec![crate::WasmType::I32],
        results: vec![crate::WasmType::I32],
    };
    let module = crate::Engine::lower_wasm_module_for(
        crate::ExecutionMode::Compiled,
        "compiled-wasm-unrolled-loop",
        [crate::WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(signature),
            locals: vec![wasmparser::ValType::I32, wasmparser::ValType::I32],
            operators: vec![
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
            .into_iter()
            .map(Ok),
        }],
        &crate::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
    )
    .unwrap();
    module
}

#[test]
fn compiled_wasm_fallback_caller_keeps_native_callee_entries() {
    crate::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.set(true));
    let caller_signature = crate::WasmSignature {
        params: vec![],
        results: vec![crate::WasmType::I32],
    };
    let callee_signature = crate::WasmSignature {
        params: vec![],
        results: vec![crate::WasmType::I32],
    };
    let helper_signature = crate::WasmSignature {
        params: vec![crate::WasmType::I32],
        results: vec![crate::WasmType::I32],
    };
    let module = crate::Engine::lower_wasm_module_for(
        crate::ExecutionMode::Compiled,
        "compiled-wasm-fallback-caller",
        [
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(caller_signature),
                locals: vec![],
                operators: vec![
                    Operator::Call { function_index: 1 },
                    Operator::I32Const { value: 0 },
                    Operator::I32Add,
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(callee_signature),
                locals: vec![],
                operators: vec![
                    // This helper is interpreter-only. Its call to the
                    // compiled leaf must still leave the fast lane.
                    Operator::TableSize { table: 0 },
                    Operator::Call { function_index: 2 },
                    Operator::I32Const { value: 0 },
                    Operator::I32Add,
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(helper_signature),
                locals: vec![],
                operators: vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::I32Const { value: 1 },
                    Operator::I32Add,
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
        ],
        &crate::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[crate::WasmTable {
            ty: wasmparser::TableType {
                element_type: wasmparser::RefType::FUNCREF,
                table64: false,
                initial: 1,
                maximum: Some(1),
                shared: false,
            },
            initializer: crate::WasmReferenceInitializer::Null.into(),
        }],
        &[],
        &[],
        &[],
    )
    .unwrap();
    let mut vm = Vm::new(crate::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 0, &[]).unwrap(),
        Some(crate::WasmValue::I32(2))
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

    // A selected native root can keep a known call to an unsupported
    // function as a VM boundary; that interpreter frame can still enter
    // a native leaf through the normal dispatcher.
    let mut root_vm = Vm::new(crate::SystemHost);
    root_vm.programs.compile_wasm_modules_at_first_entry();
    root_vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let root_instance = root_vm.instantiate_wasm_module(&module).unwrap();
    let root_environment = root_vm.root_value(root_instance.environment).unwrap();
    let root_program = root_vm
        .programs
        .find_shared(&module.program)
        .expect("registered root-closure Wasm program");
    assert!(root_vm.install_compiled_root_for_test(root_program, root_environment, 0));
    assert_eq!(
        root_vm.invoke_wasm(&root_instance, 0, &[]).unwrap(),
        Some(crate::WasmValue::I32(2))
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
    crate::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.set(true));
    let signature = crate::WasmSignature {
        params: vec![],
        results: vec![crate::WasmType::I32],
    };
    let owner = crate::Engine::lower_wasm_i32_module(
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
    .unwrap();
    let module = crate::Engine::lower_wasm_module_for(
        crate::ExecutionMode::Compiled,
        "compiled-wasm-known-fallback-index",
        [
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                // The imported function occupies absolute index zero, so
                // defined function one is absolute index two/local index
                // one in this residual program.
                operators: vec![Operator::Call { function_index: 2 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                // TableSize remains interpreter-only. Its known call to
                // the native leaf must survive the fallback boundary.
                operators: vec![
                    Operator::TableSize { table: 0 },
                    Operator::Drop,
                    Operator::Call { function_index: 3 },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            crate::WasmFunctionBody {
                ty: crate::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![Operator::I32Const { value: 42 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
        ],
        &crate::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[crate::WasmTable {
            ty: wasmparser::TableType {
                element_type: wasmparser::RefType::FUNCREF,
                table64: false,
                initial: 1,
                maximum: Some(1),
                shared: false,
            },
            initializer: crate::WasmReferenceInitializer::Null.into(),
        }],
        &[],
        &[crate::WasmFunctionImport {
            exact: false,
            ty: crate::WasmCallableType::Embedded(signature),
            name: crate::WasmImportName {
                index: 0,
                module: "owner".into(),
                name: "get".into(),
            },
        }],
        &[],
    )
    .unwrap();
    let mut vm = Vm::new(crate::SystemHost);
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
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
        Some(crate::WasmValue::I32(42))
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
