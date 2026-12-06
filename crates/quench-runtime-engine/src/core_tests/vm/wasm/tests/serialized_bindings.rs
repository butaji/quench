//! Wasm runtime tests: serialized bindings.

use super::*;

const TAG_COLLISION_TEST_BITS: u64 = 0x7ffc_1234_5678_9abc;

/// Writes `program` to a temporary binary named for `kind` and reads back the decoded copy.
fn reload_through_binary(program: &ResidualProgram, kind: &str) -> ResidualProgram {
    let path = std::env::temp_dir().join(format!("quench-{kind}-owner-{}.qbc", std::process::id()));
    program.write_binary(&path).unwrap();
    let decoded = ResidualProgram::read_binary(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    decoded
}

/// The memory of `instance`: slot 0 of its environment.
fn instance_memory(vm: &Vm, instance: &quench_runtime::WasmInstance) -> Value {
    vm.core
        .heap
        .environment_slot(instance_environment(vm, instance), 0)
        .unwrap()
}

fn instance_environment(vm: &Vm, instance: &quench_runtime::WasmInstance) -> Value {
    vm.root_value(instance.environment).unwrap()
}

/// The `(i64, f64, v128)` signature shared by both bundle functions.
fn bundle_signature() -> quench_runtime::WasmSignature {
    quench_runtime::WasmSignature {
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
    }
}

/// Function 0 returns its three arguments after storing them to the global; function 1
/// calls function 0 with its arguments.
fn lower_bundle_owners(signature: &quench_runtime::WasmSignature) -> quench_runtime::WasmFunction {
    quench_runtime::Engine::lower_wasm_module_with_globals(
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
        .map(|operators| embedded_body(signature.clone(), operators)),
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::I32(0).into(),
            mutable: true,
        }],
    )
    .unwrap()
}

/// The arguments of the bundle call, each carrying the tag-collision bits.
fn bundle_values() -> [quench_runtime::WasmValue; 3] {
    [
        quench_runtime::WasmValue::I64(TAG_COLLISION_TEST_BITS as i64),
        quench_runtime::WasmValue::F64(TAG_COLLISION_TEST_BITS),
        quench_runtime::WasmValue::V128(
            u128::from(TAG_COLLISION_TEST_BITS)
                | (u128::from(TAG_COLLISION_TEST_BITS) << u64::BITS),
        ),
    ]
}

#[test]
fn serialized_multi_result_bundles_trace_raw_scalars_and_guard_scalar_entry_effects() {
    let mut function = lower_bundle_owners(&bundle_signature());
    function.module.program = Rc::new(reload_through_binary(&function.module.program, "multi"));
    let values = bundle_values();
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
    assert!(vm.call_stack.frames.is_empty());
    assert_eq!(vm.program_state.programs.len(), 1);
    assert!(vm.release_root(root));
}

/// Two bodies over one memory: a 64-bit atomic store and load, and a grow.
fn memory_owner_bodies() -> [quench_runtime::WasmFunctionBody<
    std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
>; 2] {
    let memarg = wasmparser::MemArg {
        align: 0,
        max_align: 3,
        offset: 0,
        memory: 0,
    };
    let i64_unary = || quench_runtime::WasmSignature {
        params: vec![quench_runtime::WasmType::I64],
        results: vec![quench_runtime::WasmType::I64],
    };
    [
        embedded_body(
            i64_unary(),
            vec![
                Operator::I64Const { value: 0 },
                Operator::LocalGet { local_index: 0 },
                Operator::I64AtomicStore { memarg },
                Operator::I64Const { value: 0 },
                Operator::I64AtomicLoad { memarg },
                Operator::End,
            ],
        ),
        embedded_body(
            i64_unary(),
            vec![
                Operator::LocalGet { local_index: 0 },
                Operator::MemoryGrow { mem: 0 },
                Operator::End,
            ],
        ),
    ]
}

/// A module whose memory owners are instantiated independently: one 64-bit memory that
/// may grow to two pages, holding the tag-collision bits in a data segment.
fn lower_memory_owners_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_state(
        "memory-owners",
        memory_owner_bodies(),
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
    .unwrap()
}

/// Asserts that a memory address whose constant is no longer an integer fails validation.
fn assert_corrupt_memory_address_fails_validation(program: &ResidualProgram) {
    let mut invalid = program.clone();
    let address = invalid
        .function(0)
        .code
        .iter()
        .map(|packed| invalid.function(0).widened(*packed))
        .find(|instruction| instruction.op().is_wasm_memory_address())
        .unwrap();
    invalid.constants[address.constant_index()] = quench_runtime::bytecode::Constant::Number(0.0);
    assert!(invalid.validate().is_err());
}

#[test]
fn serialized_memory_bindings_trace_independent_instances_and_raw_bits() {
    let mut module = lower_memory_owners_module();
    module.program = Rc::new(reload_through_binary(&module.program, "memory"));
    assert_corrupt_memory_address_fails_validation(&module.program);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let first_memory = instance_memory(&vm, &first);
    let second_memory = instance_memory(&vm, &second);
    assert_ne!(first_memory, second_memory);
    while !vm.core.heap.should_collect() {
        vm.core
            .heap
            .alloc(Cell::WasmBits64(TAG_COLLISION_TEST_BITS));
    }
    let third = vm.instantiate_wasm_module(&module).unwrap();
    assert!(
        !vm.core.heap.should_collect(),
        "instantiation is a collection boundary"
    );
    assert!(vm.core.heap.is_live(first_memory));
    assert!(vm.core.heap.is_live(second_memory));
    assert!(vm.release_root(third.environment));
    assert_first_instance_stores_to_its_own_memory(&mut vm, &module, &first, second_memory);
    assert_first_instance_grows_its_own_memory(
        &mut vm,
        &module,
        &first,
        first_memory,
        second_memory,
    );
    assert_released_first_instance_drops_its_memory(
        &mut vm,
        &module,
        &first,
        first_memory,
        second_memory,
    );
}

/// Asserts that the first instance's store and grow change its own memory only, and
/// that the second instance's bytes stay as they were.
fn assert_first_instance_stores_to_its_own_memory(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    first: &quench_runtime::WasmInstance,
    second_memory: Value,
) {
    assert!(
        vm.execute_wasm(
            &module.function(0).unwrap(),
            &[quench_runtime::WasmValue::I64(0)]
        )
        .is_err()
    );
    assert_eq!(
        vm.invoke_wasm(first, 0, &[quench_runtime::WasmValue::I64(-1)])
            .unwrap(),
        Some(quench_runtime::WasmValue::I64(-1))
    );
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_memory_bytes(second_memory).unwrap()[..std::mem::size_of::<u64>()],
        TAG_COLLISION_TEST_BITS.to_le_bytes()
    );
}

/// Asserts that the first instance's grow extends its own memory only, and that the
/// second instance keeps one page.
fn assert_first_instance_grows_its_own_memory(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    first: &quench_runtime::WasmInstance,
    first_memory: Value,
    second_memory: Value,
) {
    assert_eq!(
        vm.invoke_wasm(first, 1, &[quench_runtime::WasmValue::I64(1)])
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
}

/// Asserts that a foreign VM cannot call the first instance, and that releasing its root
/// frees its memory while the second instance's memory stays live.
fn assert_released_first_instance_drops_its_memory(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    first: &quench_runtime::WasmInstance,
    first_memory: Value,
    second_memory: Value,
) {
    let mut foreign = Vm::new(quench_runtime::SystemHost);
    assert!(
        foreign
            .invoke_wasm(first, 1, &[quench_runtime::WasmValue::I64(0)])
            .is_err()
    );
    assert!(vm.release_root(first.environment));
    assert!(
        vm.invoke_wasm(first, 1, &[quench_runtime::WasmValue::I64(0)])
            .is_err()
    );
    vm.collect_now(module.residual());
    assert!(!vm.core.heap.is_live(first_memory));
    assert!(vm.core.heap.is_live(second_memory));
    assert!(vm.call_stack.frames.is_empty());
}

/// Two bodies over one passive data segment: a `memory.init` of three arguments, and a
/// `data.drop`.
fn segment_owner_bodies() -> [quench_runtime::WasmFunctionBody<
    std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
>; 2] {
    [
        embedded_body(
            quench_runtime::WasmSignature {
                params: vec![quench_runtime::WasmType::I32; 3],
                results: vec![],
            },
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
        embedded_body(
            quench_runtime::WasmSignature {
                params: vec![],
                results: vec![],
            },
            vec![Operator::DataDrop { data_index: 0 }, Operator::End],
        ),
    ]
}

fn lower_segment_owners_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_state(
        "segment-owners",
        segment_owner_bodies(),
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
    .unwrap()
}

#[test]
fn serialized_bulk_bindings_share_immutable_facts_and_drop_only_the_instance_owner() {
    let mut module = lower_segment_owners_module();
    module.program = Rc::new(reload_through_binary(&module.program, "segment"));
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let first = vm.instantiate_wasm_module(&module).unwrap();
    let second = vm.instantiate_wasm_module(&module).unwrap();
    let memory = instance_memory(&vm, &first);
    let data = vm
        .heap
        .environment_slot(instance_environment(&vm, &first), 1)
        .unwrap();
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 3);
    assert!(
        vm.wasm_memory_mut(data).is_err(),
        "immutable segment bytes cannot become mutable memory"
    );
    assert_segment_init_copies_bytes(&mut vm, &module, &first, memory);
    vm.invoke_wasm(&first, 1, &[]).unwrap();
    vm.collect_now(module.residual());
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 2);
    assert_eq!(
        vm.core
            .heap
            .environment_slot(instance_environment(&vm, &first), 1),
        Some(Value::UNDEFINED)
    );
    vm.invoke_wasm(&second, 0, &segment_init_args()).unwrap();
    assert!(vm.call_stack.frames.is_empty());
    assert!(vm.release_root(first.environment));
    assert!(vm.release_root(second.environment));
    vm.collect_now(module.residual());
    assert_eq!(Rc::strong_count(&module.data[0].bytes), 1);
}

/// The `memory.init` arguments: copy the first eight bytes of the segment to offset 0.
fn segment_init_args() -> [quench_runtime::WasmValue; 3] {
    let length = std::mem::size_of::<u64>() as i32;
    [
        quench_runtime::WasmValue::I32(0),
        quench_runtime::WasmValue::I32(0),
        quench_runtime::WasmValue::I32(length),
    ]
}

/// Asserts that `memory.init` of the first instance copies the segment's first eight
/// bytes into `memory`.
fn assert_segment_init_copies_bytes(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    first: &quench_runtime::WasmInstance,
    memory: Value,
) {
    vm.invoke_wasm(first, 0, &segment_init_args()).unwrap();
    vm.collect_now(module.residual());
    assert_eq!(
        vm.wasm_memory_bytes(memory).unwrap()[..std::mem::size_of::<u64>()],
        TAG_COLLISION_TEST_BITS.to_le_bytes()
    );
}
