//! Wasm runtime tests: indirect call signatures.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

#[test]
fn compiled_wasm_indirect_call_spills_large_signature_arguments() {
    let signature = quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32; 9],
        results: vec![quench_runtime::WasmType::I32],
    };
    let mut callee_operators = (0..9)
        .map(|local_index| Operator::LocalGet { local_index })
        .collect::<Vec<_>>();
    callee_operators.extend((0..8).map(|_| Operator::I32Add));
    callee_operators.push(Operator::End);
    let mut caller_operators = (1..=9)
        .map(|value| Operator::I32Const { value })
        .collect::<Vec<_>>();
    caller_operators.push(Operator::I32Const { value: 0 });
    caller_operators.push(Operator::CallIndirect {
        type_index: 0,
        table_index: 0,
    });
    caller_operators.push(Operator::End);

    let module = quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-large-signature",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature),
                locals: vec![],
                operators: callee_operators.into_iter().map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![quench_runtime::WasmType::I32],
                }),
                locals: vec![],
                operators: caller_operators.into_iter().map(Ok),
            },
        ],
        &quench_runtime::WasmTypes::from_functions([
            wasmparser::FuncType::new(
                std::iter::repeat_n(wasmparser::ValType::I32, 9),
                [wasmparser::ValType::I32],
            ),
            wasmparser::FuncType::new([], [wasmparser::ValType::I32]),
        ]),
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
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(45))
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller compiled");
    // The indirect call enters the eligible nine-parameter callee in native code through
    // its table row, spilling its arguments to the call's frame: only the caller is entered
    // from the VM.
    assert_eq!(compiled.native_entries(0), Some(0));
    assert_eq!(compiled.native_entries(1), Some(1));
    assert_eq!(compiled.direct_reference_entries(0), Some(0));
}

#[test]
fn compiled_wasm_indirect_call_with_no_result_uses_compiled_callee() {
    let module = quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-no-result",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![],
                }),
                locals: vec![],
                operators: vec![Operator::End].into_iter().map(Ok),
            },
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![quench_runtime::WasmType::I32],
                }),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::I32Const { value: 42 },
                    Operator::End,
                ]
                .into_iter()
                .map(Ok),
            },
        ],
        &quench_runtime::WasmTypes::from_functions([
            wasmparser::FuncType::new([], []),
            wasmparser::FuncType::new([], [wasmparser::ValType::I32]),
        ]),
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
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42))
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller compiled");
    assert_eq!(compiled.native_entries(0), Some(0));
    assert_eq!(compiled.native_entries(1), Some(1));
    assert_eq!(compiled.direct_reference_entries(0), Some(0));
}

#[test]
fn compiled_wasm_indirect_call_propagates_native_oob_trap() {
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
        "compiled-indirect-native-oob-trap",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    Operator::I32Const { value: 65_536 },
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
    let instance = vm.instantiate_wasm_module(&module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::OutOfBoundsMemory)
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller compiled");
    assert_eq!(compiled.native_entries(0), Some(0));
    assert_eq!(compiled.native_entries(1), Some(1));
    assert_eq!(compiled.direct_reference_entries(0), Some(0));
}

#[test]
fn compiled_wasm_indirect_call_propagates_nested_callout_error() {
    let signature = quench_runtime::WasmSignature {
        params: vec![],
        results: vec![quench_runtime::WasmType::I32],
    };
    let module = quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-nested-callout-error",
        [
            quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
                locals: vec![],
                operators: vec![
                    // The direct native target raises through its own
                    // reference-call helper on the uninitialized slot.
                    Operator::I32Const { value: 1 },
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
            initializer: quench_runtime::WasmReferenceInitializer::Function(0).into(),
        }],
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.programs.compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::UndefinedElement)
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller and target compiled");
    assert_eq!(compiled.direct_reference_entries(0), Some(0));
}
