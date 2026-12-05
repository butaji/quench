//! Wasm runtime tests: serialized bindings.

use super::*;

#[test]
fn serialized_multi_result_bundles_trace_raw_scalars_and_guard_scalar_entry_effects() {
    const TAG_COLLISION_TEST_BITS: u64 = 0x7ffc_1234_5678_9abc;
    let signature = quench_runtime::WasmSignature {
        params: vec![
            quench_runtime::WasmType::I64,
            quench_runtime::WasmType::F64,
            quench_runtime::WasmType::V128,
        ],
        results: vec![
            quench_runtime::WasmType::I64,
            quench_runtime::WasmType::F64,
            quench_runtime::WasmType::V128,
        ],
    };
    let mut function = quench_runtime::Engine::lower_wasm_module_with_globals(
        "bundle-owners",
        1,
        [
            vec![
                Operator::I32Const { value: 1 },
                Operator::GlobalSet { global_index: 0 },
                Operator::LocalGet { local_index: 0 },
                Operator::LocalGet { local_index: 1 },
                Operator::V128Const {
                    value: (u128::from(TAG_COLLISION_TEST_BITS)
                        | (u128::from(TAG_COLLISION_TEST_BITS) << u64::BITS))
                        .into(),
                },
                Operator::End,
            ],
            vec![
                Operator::LocalGet { local_index: 0 },
                Operator::LocalGet { local_index: 1 },
                Operator::LocalGet { local_index: 2 },
                Operator::Call { function_index: 0 },
                Operator::End,
            ],
        ]
        .into_iter()
        .map(|operators| quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            locals: vec![],
            operators: operators.into_iter().map(Ok),
        }),
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::I32(0).into(),
            mutable: true,
        }],
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!("quench-multi-owner-{}.qbc", std::process::id()));
    function.module.program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    function.module.program = Rc::new(decoded);
    let values = [
        quench_runtime::WasmValue::I64(TAG_COLLISION_TEST_BITS as i64),
        quench_runtime::WasmValue::F64(TAG_COLLISION_TEST_BITS),
        quench_runtime::WasmValue::V128(
            u128::from(TAG_COLLISION_TEST_BITS)
                | (u128::from(TAG_COLLISION_TEST_BITS) << u64::BITS),
        ),
    ];
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm(&function).unwrap();
    assert!(vm.invoke_wasm(&instance, 1, &values).is_err());
    assert_eq!(
        vm.wasm_global(&instance, 0).unwrap(),
        quench_runtime::WasmValue::I32(0)
    );
    let environment = vm.root_value(instance.environment).unwrap();
    let bundle = vm
        .execute_wasm_in_environment(&function, &values, environment)
        .unwrap();
    let root = vm.root(bundle);
    vm.collect_now(function.residual());
    assert_eq!(vm.root_value(root), Some(bundle));
    assert_eq!(vm.decode_wasm_results(&function, bundle).unwrap(), values);
    assert_eq!(
        vm.invoke_wasm_values(&instance, 1, &values).unwrap(),
        values
    );
    assert_eq!(
        vm.wasm_global(&instance, 0).unwrap(),
        quench_runtime::WasmValue::I32(1)
    );
    assert!(vm.frames.is_empty());
    assert_eq!(vm.programs.len(), 1);
    assert!(vm.release_root(root));
}

#[test]
fn serialized_memory_bindings_trace_independent_instances_and_raw_bits() {
    const TAG_COLLISION_TEST_BITS: u64 = 0x7ffc_1234_5678_9abc;
    let memarg = wasmparser::MemArg {
        align: 0,
        max_align: 3,
        offset: 0,
        memory: 0,
    };
    let mut module = quench_runtime::Engine::lower_wasm_module_with_state(
        "memory-owners",
        [
            (
                vec![quench_runtime::WasmType::I64],
                vec![quench_runtime::WasmType::I64],
                vec![
                    Operator::I64Const { value: 0 },
                    Operator::LocalGet { local_index: 0 },
                    Operator::I64AtomicStore { memarg },
                    Operator::I64Const { value: 0 },
                    Operator::I64AtomicLoad { memarg },
                    Operator::End,
                ],
            ),
            (
                vec![quench_runtime::WasmType::I64],
                vec![quench_runtime::WasmType::I64],
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::MemoryGrow { mem: 0 },
                    Operator::End,
                ],
            ),
        ]
        .into_iter()
        .map(
            |(params, results, operators)| quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params,
                    results,
                }),
                locals: vec![],
                operators: operators.into_iter().map(Ok),
            },
        ),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[quench_runtime::WasmMemory {
            import: None,
            ty: wasmparser::MemoryType {
                initial: 1,
                maximum: Some(2),
                memory64: true,
                shared: false,
                page_size_log2: None,
            },
        }],
        &[quench_runtime::WasmData {
            mode: quench_runtime::WasmDataMode::Active {
                memory: 0,
                offset: quench_runtime::WasmValue::I64(0).into(),
            },
            bytes: Rc::new(TAG_COLLISION_TEST_BITS.to_le_bytes().to_vec()),
        }],
    )
    .unwrap();
    let path = std::env::temp_dir().join(format!("quench-memory-owner-{}.qbc", std::process::id()));
    module.program.write_binary(&path).unwrap();
    module.program = Rc::new(ResidualProgram::read_binary(&path).unwrap());
    std::fs::remove_file(path).unwrap();
    let mut invalid = (*module.program).clone();
    let address = invalid
        .function(0)
        .code
        .iter()
        .map(|packed| invalid.function(0).widened(*packed))
        .find(|instruction| instruction.op().is_wasm_memory_address())
        .unwrap();
    invalid.constants[address.constant_index()] = quench_runtime::bytecode::Constant::Number(0.0);
    assert!(invalid.validate().is_err());
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let memory = |vm: &Vm, instance: &quench_runtime::WasmInstance| {
        vm.heap
            .environment_slot(vm.root_value(instance.environment).unwrap(), 0)
            .unwrap()
    };
    let first_memory = memory(&vm, &first);
    let second_memory = memory(&vm, &second);
    assert_ne!(first_memory, second_memory);
    while !vm.heap.should_collect() {
        vm.heap.alloc(Cell::WasmBits64(TAG_COLLISION_TEST_BITS));
    }
    let third = vm.instantiate_wasm_module(&module).unwrap();
    assert!(
        !vm.heap.should_collect(),
        "instantiation is a collection boundary"
    );
    assert!(vm.heap.is_live(first_memory));
    assert!(vm.heap.is_live(second_memory));
    assert!(vm.release_root(third.environment));
    assert!(
        vm.execute_wasm(
            &module.function(0).unwrap(),
            &[quench_runtime::WasmValue::I64(0)]
        )
        .is_err()
    );
    assert_eq!(
        vm.invoke_wasm(&first, 0, &[quench_runtime::WasmValue::I64(-1)])
            .unwrap(),
        Some(quench_runtime::WasmValue::I64(-1))
    );
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_memory_bytes(second_memory).unwrap()[..std::mem::size_of::<u64>()],
        TAG_COLLISION_TEST_BITS.to_le_bytes()
    );
    assert_eq!(
        vm.invoke_wasm(&first, 1, &[quench_runtime::WasmValue::I64(1)])
            .unwrap(),
        Some(quench_runtime::WasmValue::I64(1))
    );
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_memory_bytes(first_memory).unwrap().len(),
        2 * quench_runtime::wasm::memory::WASM_PAGE_BYTES
    );
    assert_eq!(
        vm.wasm_memory_bytes(second_memory).unwrap().len(),
        quench_runtime::wasm::memory::WASM_PAGE_BYTES
    );
    let mut foreign = Vm::new(quench_runtime::SystemHost);
    assert!(
        foreign
            .invoke_wasm(&first, 1, &[quench_runtime::WasmValue::I64(0)])
            .is_err()
    );
    assert!(vm.release_root(first.environment));
    assert!(
        vm.invoke_wasm(&first, 1, &[quench_runtime::WasmValue::I64(0)])
            .is_err()
    );
    vm.collect_now(module.residual());
    assert!(!vm.heap.is_live(first_memory));
    assert!(vm.heap.is_live(second_memory));
    assert!(vm.frames.is_empty());
}

#[test]
fn serialized_bulk_bindings_share_immutable_facts_and_drop_only_the_instance_owner() {
    const TAG_COLLISION_TEST_BITS: u64 = 0x7ffc_1234_5678_9abc;
    let mut module = quench_runtime::Engine::lower_wasm_module_with_state(
        "segment-owners",
        [
            (
                vec![quench_runtime::WasmType::I32; 3],
                vec![
                    Operator::LocalGet { local_index: 0 },
                    Operator::LocalGet { local_index: 1 },
                    Operator::LocalGet { local_index: 2 },
                    Operator::MemoryInit {
                        data_index: 0,
                        mem: 0,
                    },
                    Operator::End,
                ],
            ),
            (
                vec![],
                vec![Operator::DataDrop { data_index: 0 }, Operator::End],
            ),
        ]
        .into_iter()
        .map(|(params, operators)| quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                params,
                results: vec![],
            }),
            locals: vec![],
            operators: operators.into_iter().map(Ok),
        }),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[quench_runtime::WasmMemory {
            import: None,
            ty: wasmparser::MemoryType {
                initial: 1,
                maximum: Some(1),
                memory64: false,
                shared: false,
                page_size_log2: None,
            },
        }],
        &[quench_runtime::WasmData {
            mode: quench_runtime::WasmDataMode::Passive,
            bytes: Rc::new(TAG_COLLISION_TEST_BITS.to_le_bytes().to_vec()),
        }],
    )
    .unwrap();
    let path =
        std::env::temp_dir().join(format!("quench-segment-owner-{}.qbc", std::process::id()));
    module.program.write_binary(&path).unwrap();
    module.program = Rc::new(ResidualProgram::read_binary(&path).unwrap());
    std::fs::remove_file(path).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let environment = |vm: &Vm, instance: &quench_runtime::WasmInstance| {
        vm.root_value(instance.environment).unwrap()
    };
    let memory = vm
        .heap
        .environment_slot(environment(&vm, &first), 0)
        .unwrap();
    let data = vm
        .heap
        .environment_slot(environment(&vm, &first), 1)
        .unwrap();
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 3);
    assert!(
        vm.wasm_memory_mut(data).is_err(),
        "immutable segment bytes cannot become mutable memory"
    );
    let length = std::mem::size_of::<u64>() as i32;
    vm.invoke_wasm(
        &first,
        0,
        &[
            quench_runtime::WasmValue::I32(0),
            quench_runtime::WasmValue::I32(0),
            quench_runtime::WasmValue::I32(length),
        ],
    )
    .unwrap();
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_memory_bytes(memory).unwrap()[..length as usize],
        TAG_COLLISION_TEST_BITS.to_le_bytes()
    );
    vm.invoke_wasm(&first, 1, &[]).unwrap();
    vm.collect_now(module.residual());
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 2);
    assert_eq!(
        vm.heap.environment_slot(environment(&vm, &first), 1),
        Some(Value::UNDEFINED)
    );
    vm.invoke_wasm(
        &second,
        0,
        &[
            quench_runtime::WasmValue::I32(0),
            quench_runtime::WasmValue::I32(0),
            quench_runtime::WasmValue::I32(length),
        ],
    )
    .unwrap();
    assert!(vm.frames.is_empty());
    assert!(vm.release_root(first.environment));
    assert!(vm.release_root(second.environment));
    vm.collect_now(module.residual());
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 1);
}
