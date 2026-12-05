//! Wasm runtime tests: indirect call memory.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

#[test]
fn compiled_wasm_indirect_call_refreshes_guarded_memory_after_growth() {
    for indirect in [false, true] {
        let signature = quench_runtime::WasmSignature {
            params: vec![],
            results: vec![quench_runtime::WasmType::I32],
        };
        let memarg = wasmparser::MemArg {
            align: 2,
            max_align: 2,
            offset: 0,
            memory: 0,
        };
        let vector = wasmparser::MemArg {
            align: 0,
            max_align: 4,
            offset: 0,
            memory: 0,
        };
        // The first vector bounds check reads the old length. The second must see
        // growth across the call, before any fill/helper can refresh or clobber it.
        let mut caller = vec![
            Operator::I32Const { value: 0 },
            Operator::V128Load { memarg: vector },
            Operator::Drop,
        ];
        if indirect {
            caller.extend([
                Operator::I32Const { value: 0 },
                Operator::CallIndirect {
                    type_index: 0,
                    table_index: 0,
                },
            ]);
        } else {
            // A native callee may grow via its supported indirect VM callout.
            // A direct call to the unsupported memory.grow body itself is not admitted.
            caller.push(Operator::Call { function_index: 3 });
        }
        caller.extend([
            Operator::Drop,
            Operator::I32Const { value: 65_536 },
            Operator::V128Load { memarg: vector },
            Operator::Drop,
            Operator::I32Const { value: 65_536 },
            Operator::I32Const { value: 0x5a },
            Operator::I32Const { value: 1 },
            Operator::MemoryFill { mem: 0 },
            Operator::I32Const { value: 65_536 },
            Operator::I32Load { memarg },
            Operator::End,
        ]);
        // This regression tests invalidation across actual compiled calls, not
        // inlining of the growth helper into an interpreted caller.
        let kept_before =
            quench_runtime::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.replace(true));
        let module = quench_runtime::Engine::lower_wasm_module_for(
            quench_runtime::ExecutionMode::Compiled,
            "compiled-call-growth",
            [
                quench_runtime::WasmFunctionBody {
                    ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                    locals: vec![],
                    operators: vec![
                        Operator::I32Const { value: 1 },
                        Operator::MemoryGrow { mem: 0 },
                        Operator::Drop,
                        Operator::I32Const { value: 73 },
                        Operator::End,
                    ]
                    .into_iter()
                    .map(Ok),
                },
                quench_runtime::WasmFunctionBody {
                    ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                    locals: vec![],
                    operators: caller.into_iter().map(Ok),
                },
                quench_runtime::WasmFunctionBody {
                    ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                    locals: vec![],
                    operators: vec![Operator::MemorySize { mem: 0 }, Operator::End]
                        .into_iter()
                        .map(Ok),
                },
                quench_runtime::WasmFunctionBody {
                    ty: quench_runtime::WasmCallableType::Embedded(signature),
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
            &[quench_runtime::WasmMemory {
                ty: wasmparser::MemoryType {
                    initial: 1,
                    maximum: Some(2),
                    memory64: false,
                    shared: false,
                    page_size_log2: None,
                },
                import: None,
            }],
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
            &[],
            &[],
            &[],
        );
        quench_runtime::wasm::COMPILED_CALLS_KEPT_FOR_TEST.with(|kept| kept.set(kept_before));
        let module = module.unwrap();
        let mut vm = Vm::new(quench_runtime::SystemHost);
        vm.programs.compile_wasm_modules_at_first_entry();
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        let instance = vm.instantiate_wasm_module(&module).unwrap();

        assert_eq!(
            vm.invoke_wasm(&instance, 1, &[]).unwrap(),
            Some(quench_runtime::WasmValue::I32(0x5a))
        );
        assert_eq!(
            vm.invoke_wasm(&instance, 2, &[]).unwrap(),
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
            .expect("caller compiled");
        assert_eq!(compiled.native_entries(1), Some(1));
        assert_eq!(compiled.native_entries(2), Some(1));
        // native_entries counts entry-ABI requests. The direct body call to
        // function 3 stays native without crossing that entry ABI.
    }
}

/// Two instances of `module` keep their own environments and memories; a table entry that borrows
/// the first instance's function still calls with the second instance's memory.
fn assert_foreign_instance_memory_call(vm: &mut Vm, module: &quench_runtime::WasmModule) {
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let first_env = vm.root_value(first.environment).unwrap();
    let second_env = vm.root_value(second.environment).unwrap();
    assert_ne!(first_env, second_env);
    let first_memory = vm.wasm_memory(&first, 0).unwrap();
    let second_memory = vm.wasm_memory(&second, 0).unwrap();
    vm.wasm_memory_bulk(first_memory, |stage| {
        quench_runtime::staged::wasm_memory::fill(stage, 0, 0x11, 4)
    })
    .unwrap();
    vm.wasm_memory_bulk(second_memory, |stage| {
        quench_runtime::staged::wasm_memory::fill(stage, 0, 0x22, 4)
    })
    .unwrap();

    // Point the second instance's table at the first instance's function.
    // It has the same ProgramId and signature, but must retain its own env.
    let first_function = vm.wasm_function(&first, 0).unwrap();
    let second_table = vm.wasm_table(&second, 0).unwrap();
    vm.wasm_table_fill(second_table, 0, first_function, 1)
        .unwrap();
    assert_eq!(
        vm.invoke_wasm(&second, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x1111_1111))
    );
}

/// The indirect caller and its target are compiled: the target has a native entry and no direct reference.
fn assert_indirect_targets_compiled(vm: &Vm, module: &quench_runtime::WasmModule) {
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller and target compiled");
    assert_eq!(compiled.native_entries(0), Some(1));
    assert_eq!(compiled.native_entries(1), Some(1));
    assert_eq!(compiled.direct_reference_entries(0), Some(0));
}

#[test]
fn compiled_wasm_indirect_call_uses_foreign_instance_memory() {
    let signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    };
    let memarg = wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset: 0,
        memory: 0,
    };
    let module = quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-foreign-instance-memory",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 0 },
                    Operator::I32Load { memarg },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature),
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
        &[quench_runtime::WasmMemory {
            ty: wasmparser::MemoryType {
                initial: 1,
                maximum: Some(1),
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
            import: None,
        }],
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
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    assert_foreign_instance_memory_call(&mut vm, &module);
    assert_indirect_targets_compiled(&vm, &module);
}

#[test]
fn unguarded_memory_indirect_growth_stays_on_the_vm_fallback() {
    let callee_signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![],
    };
    let caller_signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    };
    let memarg = wasmparser::MemArg {
        align: 2,
        max_align: 2,
        offset: 0,
        memory: 0,
    };
    let module = quench_runtime::Engine::lower_wasm_module_with_tables(
        "unguarded-indirect-memory-growth",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(callee_signature),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 1 },
                    Operator::MemoryGrow { mem: 0 },
                    Operator::Drop,
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(caller_signature),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::I32Const { value: 65_536 },
                    Operator::I32Const { value: 0x5a },
                    Operator::I32Const { value: 1 },
                    Operator::MemoryFill { mem: 0 },
                    Operator::I32Const { value: 65_536 },
                    Operator::I32Load { memarg },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new([], [])]),
        &[],
        &[quench_runtime::WasmMemory {
            ty: wasmparser::MemoryType {
                initial: 1,
                maximum: Some(2),
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
            import: None,
        }],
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
    )
    .unwrap();

    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    let memory = vm.wasm_memory(&instance, 0).unwrap();
    let Cell::WasmMemory { bytes, .. } = vm.heap.get_mut(memory).unwrap() else {
        panic!("memory binding must name a Wasm memory");
    };
    *bytes = std::rc::Rc::new(quench_runtime::wasm::memory::MemoryStorage::new(
        quench_runtime::wasm::memory::LinearBytes::heap(vec![0; 65_536]),
        false,
    ));
    let Cell::WasmMemory { bytes, .. } = vm.heap.get(memory).unwrap() else {
        unreachable!("memory binding was just checked");
    };
    let quench_runtime::wasm::memory::MemoryStorage::Unshared(state) = &**bytes else {
        unreachable!("memory is unshared");
    };
    assert!(state.borrow().guard().is_none());

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(0x5a))
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    assert!(
        vm.programs
            .compiled(program)
            .flatten()
            .is_none_or(|compiled| compiled.native_entries(1).is_none())
    );
}
