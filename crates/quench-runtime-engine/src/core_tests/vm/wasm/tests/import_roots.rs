//! Wasm runtime tests: import roots.

use super::*;

#[test]
fn tag_import_roots_transfer_identity_without_retaining_exporter_environment() {
    type Body = quench_runtime::WasmFunctionBody<
        std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
    >;
    let types = quench_runtime::WasmTypes::from_functions([
        wasmparser::FuncType::new([wasmparser::ValType::I32], []),
        wasmparser::FuncType::new([], [wasmparser::ValType::I32]),
    ]);
    let make = |tags: &[quench_runtime::WasmTag]| {
        quench_runtime::Engine::lower_wasm_module_with_tags(
            "tag-root-owner",
            std::iter::empty::<Body>(),
            &types,
            &[],
            &[],
            &[],
            &[],
            &[],
            &[],
            tags,
        )
    };
    let exported = make(&[
        quench_runtime::WasmTag {
            ty: 0,
            import: None,
        },
        quench_runtime::WasmTag {
            ty: 0,
            import: None,
        },
    ])
    .unwrap();
    assert!(
        make(&[quench_runtime::WasmTag {
            ty: 1,
            import: None
        }])
        .is_err()
    );
    assert!(
        make(&[quench_runtime::WasmTag {
            ty: u32::MAX,
            import: None
        }])
        .is_err()
    );
    let imported = make(&[quench_runtime::WasmTag {
        ty: 0,
        import: Some(quench_runtime::WasmImportName {
            index: 0,
            module: "owner".into(),
            name: "tag".into(),
        }),
    }])
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = vm.instantiate_wasm_module(&exported).unwrap();
    let owner_env = vm.root_value(owner.environment).unwrap();
    let tag = vm.wasm_tag(&owner, 0).unwrap();
    assert_ne!(tag, vm.wasm_tag(&owner, 1).unwrap());
    let other_owner = vm.instantiate_wasm_module(&exported).unwrap();
    assert_ne!(tag, vm.wasm_tag(&other_owner, 0).unwrap());
    vm.release_root(other_owner.environment);
    let handle = vm.root(tag);
    let first = vm
        .instantiate_wasm_module_with_imports(&imported, &[handle])
        .unwrap();
    assert_eq!(vm.wasm_tag(&first, 0).unwrap(), tag);
    let second = vm
        .instantiate_wasm_module_with_imports(&imported, &[handle])
        .unwrap();
    vm.release_root(handle);
    vm.release_root(owner.environment);
    vm.release_root(first.environment);
    vm.collect_now(imported.residual());
    assert!(!vm.heap.is_live(owner_env));
    assert_eq!(vm.wasm_tag(&second, 0).unwrap(), tag);
    assert!(matches!(
        vm.heap.get(tag),
        Some(Cell::WasmTag { ty: 0, .. })
    ));
    let roots = vm.heap.root_count_for_test();
    assert!(
        vm.instantiate_wasm_module_with_imports(&imported, &[handle])
            .is_err()
    );
    assert_eq!(vm.heap.root_count_for_test(), roots);
    vm.release_root(second.environment);
    vm.collect_now(imported.residual());
    assert!(!vm.heap.is_live(tag));
}

/// The import name by which a memory import binds the exporting instance's memory.
fn owner_memory_import() -> quench_runtime::WasmImportName {
    quench_runtime::WasmImportName {
        index: 0,
        module: "owner".into(),
        name: "memory".into(),
    }
}

#[test]
fn memory_import_roots_transfer_bytes_owner_without_retaining_exporter_environment() {
    let make = |import, maximum, shared| {
        quench_runtime::Engine::lower_wasm_module_with_state(
            "memory-import-owner",
            [quench_runtime::WasmFunctionBody {
                ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                    params: vec![],
                    results: vec![],
                }),
                locals: vec![],
                operators: [Operator::End].into_iter().map(Ok),
            }],
            &quench_runtime::WasmTypes::default(),
            &[],
            &[quench_runtime::WasmMemory {
                ty: wasmparser::MemoryType {
                    initial: 1,
                    maximum,
                    memory64: false,
                    shared,
                    page_size_log2: None,
                },
                import,
            }],
            &[],
        )
        .unwrap()
    };
    for shared in [false, true] {
        let exported = make(None, Some(3), shared);
        let imported = make(Some(owner_memory_import()), Some(4), shared);
        let mut vm = Vm::new(quench_runtime::SystemHost);
        let owner = vm.instantiate_wasm_module(&exported).unwrap();
        let owner_env = vm.root_value(owner.environment).unwrap();
        let memory = vm.wasm_memory(&owner, 0).unwrap();
        let handle = vm.root(memory);
        let mismatched = make(Some(owner_memory_import()), Some(4), !shared);
        let roots = vm.heap.root_count_for_test();
        assert!(
            vm.instantiate_wasm_module_with_imports(&mismatched, &[handle])
                .err()
                .unwrap()
                .wasm_link_error()
                .is_some()
        );
        assert_eq!(vm.heap.root_count_for_test(), roots);
        let first = vm
            .instantiate_wasm_module_with_imports(&imported, &[handle])
            .unwrap();
        let projected = vm.wasm_memory(&first, 0).unwrap();
        assert_eq!(projected, memory);
        let second_handle = vm.root(projected);
        let second = vm
            .instantiate_wasm_module_with_imports(&imported, &[second_handle])
            .unwrap();
        vm.release_root(handle);
        vm.release_root(second_handle);
        vm.release_root(owner.environment);
        vm.release_root(first.environment);
        vm.collect_now(imported.residual());
        assert!(!vm.heap.is_live(owner_env));
        assert_wasm_memory_maximum(&vm, memory);
        let stored = vm
            .decode_wasm_value(Value::integer(23), quench_runtime::WasmType::I32)
            .unwrap();
        quench_runtime::staged::wasm_memory_bytes::write_memory(
            &mut vm.wasm_memory_mut(memory).unwrap(),
            quench_runtime::wasm::memory::MemoryStore::I32Store,
            7,
            stored,
        )
        .unwrap();
        assert_eq!(
            vm.wasm_memory_bytes(vm.wasm_memory(&second, 0).unwrap())
                .unwrap()[7],
            23
        );
        let roots = vm.heap.root_count_for_test();
        assert!(
            vm.instantiate_wasm_module_with_imports(&imported, &[handle])
                .err()
                .unwrap()
                .wasm_link_error()
                .is_some()
        );
        assert_eq!(vm.heap.root_count_for_test(), roots);
        vm.release_root(second.environment);
        vm.collect_now(imported.residual());
        assert!(!vm.heap.is_live(memory));
    }
}

fn assert_wasm_memory_maximum(vm: &Vm, memory: Value) {
    assert!(matches!(
        vm.heap.get(memory),
        Some(Cell::WasmMemory { header, .. }) if header.ty.maximum == Some(3)
    ));
}

#[test]
fn failed_start_releases_instance_root_and_restores_shared_activation_owner() {
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "start-owner",
        0,
        0,
        false,
        [Operator::Unreachable, Operator::End].into_iter().map(Ok),
    )
    .unwrap();
    assert!(function.module.clone().with_start(1).is_err());
    let module = function.module.with_start(0).unwrap();
    let entry = module.function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let script = quench_runtime::Engine::specialize("0;", "start-owner.js").unwrap();
    vm.execute(&script).unwrap();
    let host_value = vm.heap.alloc_string("start-host-root".into());
    let host_root = vm.root(host_value);
    let roots = vm.heap.root_count_for_test();
    // A module carrying an instantiation effect cannot bypass that effect
    // through the unbound entry API, including when it has no state slots.
    assert!(
        vm.execute_wasm(&entry, &[])
            .unwrap_err()
            .wasm_trap()
            .is_none()
    );
    for _ in 0..3 {
        assert_eq!(
            vm.instantiate_wasm_module(&module)
                .err()
                .unwrap()
                .wasm_trap(),
            Some(quench_runtime::WasmTrap::Unreachable)
        );
        assert_eq!(vm.active_program, ProgramId::MAIN);
        assert!(vm.frames.is_empty());
        assert_eq!(vm.heap.root_count_for_test(), roots);
        vm.collect_now(&script);
        assert_eq!(vm.root_value(host_root), Some(host_value));
        assert!(vm.heap.is_string(host_value));
    }
    vm.release_root(host_root);
}

#[test]
fn global_import_roots_transfer_identity_and_trace_replaced_reference_payloads() {
    type Empty = std::iter::Empty<Result<Operator<'static>, wasmparser::BinaryReaderError>>;
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = quench_runtime::Engine::lower_wasm_module_definition::<Empty>(
        "global-owner",
        [],
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::ExternRef(Value::NULL).into(),
            mutable: true,
        }],
    )
    .unwrap();
    let importer = quench_runtime::Engine::lower_wasm_module_definition::<Empty>(
        "global-importer",
        [],
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmGlobalInitializer::Import {
                ty: quench_runtime::WasmType::EXTERNREF,
                name: quench_runtime::WasmImportName {
                    index: 0,
                    module: "owner".into(),
                    name: "global".into(),
                },
            },
            mutable: true,
        }],
    )
    .unwrap();
    let first = vm.instantiate_wasm_module(&owner).unwrap();
    let first_env = vm.root_value(first.environment).unwrap();
    let binding = vm.wasm_global_binding(&first, 0).unwrap();
    let payload = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
    vm.wasm_global_store(binding, payload).unwrap();
    let handle = vm.root(binding);
    let second = vm
        .instantiate_wasm_module_with_imports(&importer, &[handle])
        .unwrap();
    assert_eq!(vm.wasm_global_binding(&second, 0).unwrap(), binding);
    assert!(vm.release_root(handle));
    assert!(vm.release_root(first.environment));
    vm.collect_now(importer.residual());
    assert!(!vm.heap.is_live(first_env));
    assert!(vm.heap.is_live(payload));
    assert_eq!(
        vm.wasm_global(&second, 0).unwrap(),
        quench_runtime::WasmValue::ExternRef(payload)
    );
    let replacement = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
    vm.wasm_global_store(binding, replacement).unwrap();
    vm.collect_now(importer.residual());
    assert!(!vm.heap.is_live(payload));
    assert!(vm.heap.is_live(replacement));
    let third_handle = vm.root(vm.wasm_global_binding(&second, 0).unwrap());
    let third = vm
        .instantiate_wasm_module_with_imports(&importer, &[third_handle])
        .unwrap();
    assert_eq!(vm.wasm_global_binding(&third, 0).unwrap(), binding);
    assert!(vm.release_root(third_handle));
    assert!(vm.release_root(second.environment));
    vm.collect_now(importer.residual());
    assert_eq!(
        vm.wasm_global(&third, 0).unwrap(),
        quench_runtime::WasmValue::ExternRef(replacement)
    );
    let roots = vm.heap.root_count_for_test();
    let error = vm
        .instantiate_wasm_module_with_imports(&importer, &[third_handle])
        .err()
        .unwrap();
    assert!(error.wasm_link_error().is_some());
    assert_eq!(vm.heap.root_count_for_test(), roots);
    assert!(vm.release_root(third.environment));
    vm.collect_now(importer.residual());
    assert!(!vm.heap.is_live(binding));
    assert!(!vm.heap.is_live(replacement));
}
