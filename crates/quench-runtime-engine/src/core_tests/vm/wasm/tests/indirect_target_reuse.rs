//! Wasm runtime tests: indirect target reuse.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;
use crate::compiled::indirect_profile::CompiledProgramOps2 as _;

#[test]
fn compiled_wasm_indirect_call_reuses_artifact_local_native_target() {
    let signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    };
    let module = quench_runtime::Engine::lower_wasm_module_with_elements(
        "compiled-indirect-call-artifact-cache",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![Operator::I32Const { value: 21 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![wasmparser::ValType::I32, wasmparser::ValType::I32],
                operators: vec![
                    Operator::I32Const { value: 2 },
                    Operator::LocalSet { local_index: 0 },
                    Operator::I32Const { value: 0 },
                    Operator::LocalSet { local_index: 1 },
                    Operator::Loop {
                        blockty: wasmparser::BlockType::Empty,
                    },
                    Operator::Call { function_index: 2 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::I32Add,
                    Operator::LocalSet { local_index: 1 },
                    Operator::LocalGet { local_index: 0 },
                    Operator::I32Const { value: -1 },
                    Operator::I32Add,
                    Operator::LocalTee { local_index: 0 },
                    Operator::BrIf { relative_depth: 0 },
                    Operator::End,
                    Operator::LocalGet { local_index: 1 },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature),
                locals: vec![],
                operators: vec![Operator::I32Const { value: 5 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[],
        &[],
        &[],
        &[quench_runtime::WasmTable {
            ty: wasmparser::TableType {
                element_type: wasmparser::RefType::FUNCREF,
                table64: false,
                initial: 1,
                maximum: Some(1),
                shared: false,
            },
            initializer: quench_runtime::WasmReferenceInitializer::Function(0).into(),
        }],
        &[quench_runtime::WasmElement {
            mode: quench_runtime::WasmElementMode::Active {
                table: 0,
                offset: quench_runtime::WasmValue::I32(0).into(),
            },
            element_type: wasmparser::RefType::FUNCREF,
            items: vec![quench_runtime::WasmReferenceInitializer::Function(0)].into(),
        }],
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let env = vm
        .root_value(instance.environment)
        .expect("live Wasm instance environment");
    assert!(vm.install_compiled_diagnostics_for_test(program, env));

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42))
    );
    let indirect_callers = [false, false, true, false];
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    // A target the artifact compiled is called through its row, so no call reaches the VM's
    // site profile, which only a target to promote needs.
    assert!(
        compiled
            .profiled_indirect_targets(&vm, program, env, &indirect_callers)
            .is_empty()
    );
    let table = vm.wasm_table(&instance, 0).unwrap();
    let replacement = vm.wasm_function(&instance, 3).unwrap();
    vm.wasm_table_fill(table, 0, replacement, 1).unwrap();
    assert!(
        compiled
            .profiled_indirect_targets(&vm, program, env, &indirect_callers)
            .is_empty()
    );
    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(10))
    );
    vm.collect_now(module.residual());
    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(10))
    );
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    assert_eq!(compiled.same_artifact_direct_reference_hits(), Some(0));
    assert!(compiled.reference_call_site_counts().unwrap().iter().any(
        |(function, _, total, native, fallback)| {
            *function == 2 && *total == 0 && *native == 0 && *fallback == 0
        }
    ));
}

#[test]
fn compiled_wasm_indirect_target_roots_across_reentrant_table_mutation_and_gc() {
    let signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    };
    let module = quench_runtime::Engine::lower_wasm_module_with_imports(
        "compiled-indirect-reentrant-mutation-gc",
        [
            // This target mutates its own table slot and collects while its
            // direct native body is still active, then returns the old result.
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    Operator::Call { function_index: 0 },
                    Operator::Drop,
                    Operator::I32Const { value: 42 },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![Operator::I32Const { value: 9 }, Operator::End]
                    .into_iter()
                    .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[],
        &[],
        &[],
        &[quench_runtime::WasmTable {
            ty: wasmparser::TableType {
                element_type: wasmparser::RefType::FUNCREF,
                table64: false,
                initial: 1,
                maximum: Some(1),
                shared: false,
            },
            // Function index 0 is the import, so the first definition is 1.
            initializer: quench_runtime::WasmReferenceInitializer::Function(1).into(),
        }],
        &[],
        &[quench_runtime::WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            name: quench_runtime::WasmImportName {
                index: 0,
                module: "env".into(),
                name: "mutateAndCollect".into(),
            },
        }],
    )
    .unwrap();

    let mut vm = Vm::new(quench_runtime::test_host::TestHost::default().with_test262());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Reads `WebAssembly`: the lazy namespace installs the prototypes a table's `set` comes from.
    let bootstrap =
        quench_runtime::Engine::specialize("void WebAssembly", "jit-indirect-gc-bootstrap.js")
            .unwrap();
    vm.execute(&bootstrap).unwrap();
    let helper = vm
        .compile_embedding_host_script(
            "() => { globalThis.__jitIndirectTable.set(0, globalThis.__jitIndirectReplacement); $262.gc(); return 7; }",
            "jit-indirect-reentrant-mutation-gc.js",
            (0, 0),
        )
        .unwrap();
    let callback = vm.evaluate_embedding_compiled_script(&helper).unwrap();
    let imported = vm
        .create_wasm_host_function(
            "mutateAndCollect",
            quench_runtime::heap::WasmHostTarget::Js(callback),
            signature,
        )
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();
    let table = vm.wasm_table(&instance, 0).unwrap();
    let replacement = vm.wasm_function(&instance, 2).unwrap();
    let replacement_wrapper = vm.wasm_js_function(replacement, Some(2)).unwrap();
    vm.set_named(
        module.residual(),
        vm.realm.globals,
        "__jitIndirectTable",
        table,
    )
    .unwrap();
    vm.set_named(
        module.residual(),
        vm.realm.globals,
        "__jitIndirectReplacement",
        replacement_wrapper,
    )
    .unwrap();

    let roots_before = vm.heap.root_count_for_test();
    let collections_before = vm.heap.collection_epoch();
    assert_eq!(
        vm.invoke_wasm(&instance, 3, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42)),
        "the active native callee must finish after the callback replaces its table entry"
    );
    assert_eq!(vm.heap.collection_epoch(), collections_before + 1);
    assert_eq!(vm.wasm_table_get(table, 0).unwrap(), replacement);
    assert_eq!(vm.heap.root_count_for_test(), roots_before);

    assert_eq!(
        vm.invoke_wasm(&instance, 3, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(9))
    );
    assert_eq!(vm.heap.root_count_for_test(), roots_before);
    assert_eq!(
        vm.invoke_wasm(&instance, 3, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(9)),
        "the warmed direct cache must target the replacement"
    );
    assert_eq!(vm.heap.root_count_for_test(), roots_before);
}
