//! Wasm runtime tests: indirect call signatures.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

use super::indirect_call_memory::{
    OperatorStream, module_body, one_page_memory, unit_signature, word_memarg,
};

/// The operators of the nine-parameter callee: it sums its parameters.
fn spill_callee_operators() -> Vec<Operator<'static>> {
    let mut operators = (0..9)
        .map(|local_index| Operator::LocalGet { local_index })
        .collect::<Vec<_>>();
    operators.extend((0..8).map(|_| Operator::I32Add));
    operators.push(Operator::End);
    operators
}

/// The operators of the caller: it passes nine constants through the table.
fn spill_caller_operators() -> Vec<Operator<'static>> {
    let mut operators = (1..=9)
        .map(|value| Operator::I32Const { value })
        .collect::<Vec<_>>();
    operators.push(Operator::I32Const { value: 0 });
    operators.push(Operator::CallIndirect {
        type_index: 0,
        table_index: 0,
    });
    operators.push(Operator::End);
    operators
}

fn lower_spill_module() -> quench_runtime::WasmModule {
    let signature = quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32; 9],
        results: vec![quench_runtime::WasmType::I32],
    };
    quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-large-signature",
        [
            module_body(signature, spill_callee_operators()),
            module_body(i32_result_signature(), spill_caller_operators()),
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
        &[funcref_table(1)],
    )
    .unwrap()
}

#[test]
fn compiled_wasm_indirect_call_spills_large_signature_arguments() {
    let module = lower_spill_module();
    let (mut vm, instance) = compiled_instance(&module);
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
    let module = lower_no_result_module();
    let (mut vm, instance) = compiled_instance(&module);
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

/// A callee with no results, called through the table by an indirect caller that
/// returns a constant after the call.
fn lower_no_result_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-no-result",
        [
            module_body(unit_signature(), vec![Operator::End]),
            module_body(
                i32_result_signature(),
                vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::I32Const { value: 42 },
                    Operator::End,
                ],
            ),
        ],
        &quench_runtime::WasmTypes::from_functions([
            wasmparser::FuncType::new([], []),
            wasmparser::FuncType::new([], [wasmparser::ValType::I32]),
        ]),
        &[],
        &[],
        &[],
        &[funcref_table(1)],
    )
    .unwrap()
}

#[test]
fn compiled_wasm_indirect_call_propagates_native_oob_trap() {
    let module = lower_oob_trap_module();
    let (mut vm, instance) = compiled_instance(&module);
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

/// A table-reached callee that loads past the end of its one-page memory.
fn lower_oob_trap_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-native-oob-trap",
        [
            module_body(
                i32_result_signature(),
                vec![
                    Operator::I32Const { value: 65_536 },
                    Operator::I32Load {
                        memarg: word_memarg(),
                    },
                    Operator::End,
                ],
            ),
            module_body(
                i32_result_signature(),
                vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::End,
                ],
            ),
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[],
        &[one_page_memory(1)],
        &[],
        &[funcref_table(1)],
    )
    .unwrap()
}

#[test]
fn compiled_wasm_indirect_call_propagates_nested_callout_error() {
    let module = lower_nested_callout_module();
    let (mut vm, instance) = compiled_instance(&module);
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

/// A caller reaches function 0 through table slot 0; function 0 then calls table slot 1,
/// which is out of range, and that trap propagates back through the nested callout.
fn lower_nested_callout_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-indirect-nested-callout-error",
        [
            module_body(
                i32_result_signature(),
                vec![
                    // The direct native target raises through its own
                    // reference-call helper on the uninitialized slot.
                    Operator::I32Const { value: 1 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::End,
                ],
            ),
            module_body(
                i32_result_signature(),
                vec![
                    Operator::I32Const { value: 0 },
                    Operator::CallIndirect {
                        type_index: 0,
                        table_index: 0,
                    },
                    Operator::End,
                ],
            ),
        ],
        &quench_runtime::WasmTypes::from_functions([wasmparser::FuncType::new(
            [],
            [wasmparser::ValType::I32],
        )]),
        &[],
        &[],
        &[],
        &[funcref_table(1)],
    )
    .unwrap()
}
