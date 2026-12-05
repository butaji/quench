//! Wasm runtime tests: indirect target tiering.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;
use crate::compiled::indirect_profile::CompiledProgramOps2 as _;

/// Function 0 traps, function 1 calls table entry 0 indirectly, and function 2 returns 9;
/// table 0 starts with function 0.
fn hot_target_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_tables(
        "compiled-hot-indirect-target-tier",
        [
            embedded_body(
                i32_result_signature(),
                vec![Operator::Unreachable, Operator::End],
            ),
            embedded_body(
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
            embedded_body(
                i32_result_signature(),
                vec![Operator::I32Const { value: 9 }, Operator::End],
            ),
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
    .unwrap()
}

/// Traps the hot target until the tier promotes it, then checks the promoted artifact's entries.
fn assert_hot_target_is_promoted(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    let promotion_entries = quench_runtime::vm::tier_policy::TierRows::PROCESS
        .table()
        .wasm
        .promotion_entries;
    for _ in 0..promotion_entries {
        assert_unreachable_trap(vm, instance);
    }

    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let baseline = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller installed the eager artifact");
    let tier = vm
        .programs
        .wasm_tier(program, 0)
        .expect("hot indirect target received a root tier");
    assert_eq!(baseline.native_entries(1), Some(promotion_entries as u64));
    assert_eq!(tier.native_entries(0), Some(1));
    assert_eq!(tier.direct_reference_entries(0), Some(0));
    // The promoted target belongs to a separate artifact, so the caller's code table
    // holds no entry for it: the call stays with the VM's resolver.
    assert_unreachable_trap(vm, instance);
    assert_eq!(tier.native_entries(0), Some(2));
    assert_eq!(tier.direct_reference_entries(0), Some(1));
    assert_unreachable_trap(vm, instance);
    assert_eq!(tier.native_entries(0), Some(3));
    assert_eq!(tier.direct_reference_entries(0), Some(2));
}

/// Asserts that a table write changes the profiled target before native code enters it, and
/// that a null entry takes the resolver's trap path.
fn assert_table_writes_retarget_profile(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let baseline = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("indirect caller installed the eager artifact");
    // The caller's site has profiled the exact table target. A write must change the
    // target before native code enters it, and the profile follows the table's rows.
    // Null still takes the authoritative resolver's trap path.
    let table = vm.wasm_table(instance, 0).unwrap();
    let env = vm.root_value(instance.environment).unwrap();
    let callers = [false, true];
    assert_eq!(
        baseline.profiled_indirect_targets(vm, program, env, &callers),
        [0]
    );
    let replacement = vm.wasm_function(instance, 2).unwrap();
    vm.wasm_table_fill(table, 0, replacement, 1).unwrap();
    assert!(
        baseline
            .profiled_indirect_targets(vm, program, env, &callers)
            .is_empty()
    );
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(9))
    );
    // The replacement is compiled in the caller's artifact, so its calls go through the
    // row and none reaches the callout's profile.
    assert!(
        baseline
            .profiled_indirect_targets(vm, program, env, &callers)
            .is_empty()
    );
    vm.wasm_table_fill(table, 0, Value::NULL, 1).unwrap();
    assert_eq!(
        vm.invoke_wasm(instance, 1, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::UninitializedElement)
    );
}

#[test]
fn compiled_wasm_hot_indirect_target_is_tiered_and_table_stays_dynamic() {
    let module = hot_target_module();
    // With `unreachable` rejected from the eager artifact, the target is the uncompiled
    // function this test promotes.
    crate::compiled::with_eager_unreachable_rejected_for_test(|| {
        let mut vm = Vm::new(quench_runtime::SystemHost);
        vm.programs.compile_wasm_modules_at_first_entry();
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        let instance = vm.instantiate_wasm_module(&module).unwrap();
        assert_hot_target_is_promoted(&mut vm, &module, &instance);
        assert_table_writes_retarget_profile(&mut vm, &module, &instance);
    });
}

/// Function 0 returns 42, function 1 traps after reading `table.size`, and functions 2 and 3
/// call table entries 0 and 1 indirectly; table 0 starts with functions 0 and 1.
fn diagnostics_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_elements(
        "compiled-indirect-call-site-diagnostics",
        [
            embedded_body(
                i32_result_signature(),
                vec![Operator::I32Const { value: 42 }, Operator::End],
            ),
            // TableSize stays interpreter-only, preserving a target
            // that exercises the diagnostic fallback path even when
            // small unconditional traps compile natively.
            embedded_body(
                i32_result_signature(),
                vec![
                    Operator::TableSize { table: 0 },
                    Operator::Drop,
                    Operator::Unreachable,
                    Operator::End,
                ],
            ),
            embedded_body(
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
            embedded_body(
                i32_result_signature(),
                vec![
                    Operator::I32Const { value: 1 },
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
        &[quench_runtime::WasmTable {
            ty: wasmparser::TableType {
                element_type: wasmparser::RefType::FUNCREF,
                table64: false,
                initial: 2,
                maximum: Some(2),
                shared: false,
            },
            initializer: quench_runtime::WasmReferenceInitializer::Null.into(),
        }],
        &[quench_runtime::WasmElement {
            mode: quench_runtime::WasmElementMode::Active {
                table: 0,
                offset: quench_runtime::WasmValue::I32(0).into(),
            },
            element_type: wasmparser::RefType::FUNCREF,
            items: vec![
                quench_runtime::WasmReferenceInitializer::Function(0),
                quench_runtime::WasmReferenceInitializer::Function(1),
            ]
            .into(),
        }],
    )
    .unwrap()
}

/// Asserts that the call of the compiled target goes through its row and never calls out.
fn assert_native_site_never_calls_out(vm: &mut Vm, module: &quench_runtime::WasmModule) {
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    // The compiled target is called through its row: its site never calls out.
    assert!(compiled.reference_call_site_counts().unwrap().iter().any(
        |(function, _, total, native, fallback)| {
            *function == 2 && *total == 0 && *native == 0 && *fallback == 0
        }
    ));
    assert_eq!(compiled.same_artifact_direct_reference_hits(), Some(0));
}

/// Asserts that the trapping fallback target is attributed to its call site and its target count.
fn assert_fallback_site_is_attributed(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    assert_eq!(
        vm.invoke_wasm(instance, 3, &[]).unwrap_err().wasm_trap(),
        Some(quench_runtime::WasmTrap::Unreachable)
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    assert!(compiled.reference_call_site_counts().unwrap().iter().any(
        |(function, _, total, native, fallback)| {
            *function == 3 && *total == 1 && *native == 0 && *fallback == 1
        }
    ));
    assert_eq!(compiled.same_artifact_direct_reference_hits(), Some(0));
    assert!(compiled.reference_call_target_counts().unwrap().iter().any(
        |(caller, _, target, total, native, same_artifact)| {
            *caller == 3 && *target == 1 && *total == 1 && *native == 0 && *same_artifact == 0
        }
    ));
}

#[test]
fn compiled_wasm_indirect_call_diagnostics_attribute_native_and_fallback_sites() {
    let module = diagnostics_module();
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
        vm.invoke_wasm(&instance, 2, &[]).unwrap(),
        Some(quench_runtime::WasmValue::I32(42))
    );
    assert_native_site_never_calls_out(&mut vm, &module);
    assert_fallback_site_is_attributed(&mut vm, &module, &instance);
}

/// Function 0 returns 21, function 1 returns 4, and function 2 calls the table entry named by
/// its argument; table 0 holds functions 0 and 1.
fn polymorphic_site_module() -> quench_runtime::WasmModule {
    let caller_type = quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I32],
        results: vec![quench_runtime::WasmType::I32],
    };
    quench_runtime::Engine::lower_wasm_module_with_elements(
        "compiled-indirect-call-polymorphic-site",
        [
            embedded_body(
                i32_result_signature(),
                vec![Operator::I32Const { value: 21 }, Operator::End],
            ),
            embedded_body(
                i32_result_signature(),
                vec![Operator::I32Const { value: 4 }, Operator::End],
            ),
            embedded_body(
                caller_type,
                vec![
                    Operator::LocalGet { local_index: 0 },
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
        &[funcref_table(2)],
        &[active_function_element(&[0, 1])],
    )
    .unwrap()
}

#[test]
fn compiled_wasm_indirect_call_site_calls_each_of_its_targets_through_its_row() {
    // One `call_indirect` site alternates between two table entries: each is called
    // through its own row, whatever the site called before, and the VM enters neither.
    let module = polymorphic_site_module();
    let (mut vm, instance) = compiled_instance(&module);
    for _ in 0..3 {
        for (index, expected) in [(0, 21), (1, 4)] {
            assert_eq!(
                vm.invoke_wasm(&instance, 2, &[quench_runtime::WasmValue::I32(index)])
                    .unwrap(),
                Some(quench_runtime::WasmValue::I32(expected))
            );
        }
    }
    let compiled = vm
        .programs
        .find_shared(&module.program)
        .and_then(|program| vm.programs.compiled(program).flatten())
        .expect("compiled program");
    assert_eq!(compiled.native_entries(0), Some(0));
    assert_eq!(compiled.native_entries(1), Some(0));
}
