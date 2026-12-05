//! Wasm runtime tests: indirect target reuse.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;
use crate::compiled::indirect_profile::CompiledProgramOps2 as _;

/// The callers of the indirect call in the artifact cache module: only function 2 makes one.
const INDIRECT_CALLERS: [bool; 4] = [false, false, true, false];

/// A body of `value` as its only result.
fn constant_operators(value: i32) -> Vec<Operator<'static>> {
    vec![Operator::I32Const { value }, Operator::End]
}

/// A body calling table entry 0 with type 0.
fn indirect_call_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::I32Const { value: 0 },
        Operator::CallIndirect {
            type_index: 0,
            table_index: 0,
        },
        Operator::End,
    ]
}

/// The loop of function 1: sums the results of two `call 2`s.
fn repeated_call_operators() -> Vec<Operator<'static>> {
    vec![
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
}

/// Function 2 calls table entry 0 indirectly; table 0 starts with function 0, the element segment's entry.
fn artifact_cache_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_elements(
        "compiled-indirect-call-artifact-cache",
        [
            embedded_body(i32_result_signature(), constant_operators(21)),
            quench_runtime::WasmFunctionBody {
                locals: vec![wasmparser::ValType::I32, wasmparser::ValType::I32],
                ..embedded_body(i32_result_signature(), repeated_call_operators())
            },
            embedded_body(i32_result_signature(), indirect_call_operators()),
            embedded_body(i32_result_signature(), constant_operators(5)),
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[],
        &[],
        &[],
        &[funcref_table(1)],
        &[active_function_element(&[0])],
    )
    .unwrap()
}

/// Instantiates `module` in compiled mode with the diagnostics of its program installed.
fn instantiate_with_diagnostics(
    module: &quench_runtime::WasmModule,
) -> (Vm, quench_runtime::WasmInstance) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(module).unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let env = vm
        .root_value(instance.environment)
        .expect("live Wasm instance environment");
    assert!(vm.install_compiled_diagnostics_for_test(program, env));
    (vm, instance)
}

/// Asserts that the artifact's native target is called through its row, so no call reaches the
/// VM's site profile, which only a target to promote needs.
fn assert_artifact_target_unprofiled(
    vm: &Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let env = vm
        .root_value(instance.environment)
        .expect("live Wasm instance environment");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    assert!(
        compiled
            .profiled_indirect_targets(vm, program, env, &INDIRECT_CALLERS)
            .is_empty()
    );
}

/// Asserts that a collected artifact's direct references and call-site counts are retired.
fn assert_collected_reference_sites_retired(
    vm: &Vm,
    module: &quench_runtime::WasmModule,
) {
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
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
fn compiled_wasm_indirect_call_reuses_artifact_local_native_target() {
    let module = artifact_cache_module();
    let (mut vm, instance) = instantiate_with_diagnostics(&module);

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42))
    );
    assert_artifact_target_unprofiled(&vm, &module, &instance);
    let table = vm.wasm_table(&instance, 0).unwrap();
    let replacement = vm.wasm_function(&instance, 3).unwrap();
    vm.wasm_table_fill(table, 0, replacement, 1).unwrap();
    assert_artifact_target_unprofiled(&vm, &module, &instance);
    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(10))
    );
    vm.collect_now(module.residual());
    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(10))
    );
    assert_collected_reference_sites_retired(&vm, &module);
}

/// Function 1 calls the import, function 2 is the replacement, and function 3 calls table entry 0.
fn reentrant_mutation_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_imports(
        "compiled-indirect-reentrant-mutation-gc",
        [
            // This target mutates its own table slot and collects while its
            // direct native body is still active, then returns the old result.
            embedded_body(
                i32_result_signature(),
                vec![
                    Operator::Call { function_index: 0 },
                    Operator::Drop,
                    Operator::I32Const { value: 42 },
                    Operator::End,
                ],
            ),
            embedded_body(i32_result_signature(), constant_operators(9)),
            embedded_body(i32_result_signature(), indirect_call_operators()),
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
            ty: quench_runtime::WasmCallableType::Embedded(i32_result_signature()),
            name: quench_runtime::WasmImportName {
                index: 0,
                module: "env".into(),
                name: "mutateAndCollect".into(),
            },
        }],
    )
    .unwrap()
}

/// Binds the import `mutateAndCollect` to a script that replaces table 0's entry and collects.
fn instantiate_with_reentrant_import(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    signature: quench_runtime::WasmSignature,
) -> quench_runtime::WasmInstance {
    // Reads `WebAssembly`: the lazy namespace installs the prototypes a table's `set` comes from.
    let bootstrap = quench_runtime::Engine::specialize("void WebAssembly", "jit-indirect-gc-bootstrap.js").unwrap();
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
    vm.instantiate_wasm_module_with_imports(module, &[imported_root])
        .unwrap()
}

/// Publishes table 0 and the JavaScript wrapper of function 2 as the script's globals;
/// returns the table and the function.
fn publish_table_and_replacement(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) -> (quench_runtime::Value, quench_runtime::Value) {
    let table = vm.wasm_table(instance, 0).unwrap();
    let replacement = vm.wasm_function(instance, 2).unwrap();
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
    (table, replacement)
}

#[test]
fn compiled_wasm_indirect_target_roots_across_reentrant_table_mutation_and_gc() {
    let module = reentrant_mutation_module();
    let mut vm = Vm::new(quench_runtime::test_host::TestHost::default().with_test262());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = instantiate_with_reentrant_import(
        &mut vm,
        &module,
        i32_result_signature(),
    );
    let (table, replacement) = publish_table_and_replacement(&mut vm, &module, &instance);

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
