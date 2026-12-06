//! Wasm runtime tests: import roots.

use super::*;

type EmptyOperators = std::iter::Empty<Result<Operator<'static>, wasmparser::BinaryReaderError>>;

fn tag_owner_types() -> quench_runtime::WasmTypes {
    quench_runtime::WasmTypes::from_functions([
        wasmparser::FuncType::new([wasmparser::ValType::I32], []),
        wasmparser::FuncType::new([], [wasmparser::ValType::I32]),
    ])
}

/// A tag declared in the module's own tag section, with type index `ty`.
fn owned_tag(ty: u32) -> quench_runtime::WasmTag {
    quench_runtime::WasmTag { ty, import: None }
}

/// Lowers a module without functions that declares `tags` over `types`.
fn lower_tag_owner(
    types: &quench_runtime::WasmTypes,
    tags: &[quench_runtime::WasmTag],
) -> Result<quench_runtime::WasmModule, quench_runtime::Diagnostic> {
    type Body = quench_runtime::WasmFunctionBody<
        std::vec::IntoIter<Result<Operator<'static>, wasmparser::BinaryReaderError>>,
    >;
    quench_runtime::Engine::lower_wasm_module_with_tags(
        "tag-root-owner",
        std::iter::empty::<Body>(),
        types,
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        tags,
    )
}

/// A tag whose type has results, or whose type index is out of range, does not lower.
fn assert_undeclarable_tags_are_rejected(types: &quench_runtime::WasmTypes) {
    assert!(lower_tag_owner(types, &[owned_tag(1)]).is_err());
    assert!(lower_tag_owner(types, &[owned_tag(u32::MAX)]).is_err());
}

/// Instantiating the exporter again yields a distinct tag identity.
fn assert_tag_is_scoped_to_its_owner(
    vm: &mut Vm,
    exported: &quench_runtime::WasmModule,
    owner: &quench_runtime::WasmInstance,
    tag: Value,
) {
    assert_ne!(tag, vm.wasm_tag(owner, 1).unwrap());
    let other_owner = vm.instantiate_wasm_module(exported).unwrap();
    assert_ne!(tag, vm.wasm_tag(&other_owner, 0).unwrap());
    vm.release_root(other_owner.environment);
}

/// After the root is released, importing the tag again is rejected and leaves no root behind.
fn assert_released_root_import_is_rejected(
    vm: &mut Vm,
    imported: &quench_runtime::WasmModule,
    handle: quench_runtime::RootId,
    second: &quench_runtime::WasmInstance,
) {
    let roots = vm.core.heap.root_count_for_test();
    assert!(
        vm.instantiate_wasm_module_with_imports(imported, &[handle])
            .is_err()
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    vm.release_root(second.environment);
    vm.collect_now(imported.residual());
}

/// A tag of type zero imported from the owner's `tag` export.
fn imported_owner_tag() -> quench_runtime::WasmTag {
    quench_runtime::WasmTag {
        ty: 0,
        import: Some(quench_runtime::WasmImportName {
            index: 0,
            module: "owner".into(),
            name: "tag".into(),
        }),
    }
}

#[test]
fn tag_import_roots_transfer_identity_without_retaining_exporter_environment() {
    let types = tag_owner_types();
    let exported = lower_tag_owner(&types, &[owned_tag(0), owned_tag(0)]).unwrap();
    assert_undeclarable_tags_are_rejected(&types);
    let imported = lower_tag_owner(&types, &[imported_owner_tag()]).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = vm.instantiate_wasm_module(&exported).unwrap();
    let owner_env = vm.root_value(owner.environment).unwrap();
    let tag = vm.wasm_tag(&owner, 0).unwrap();
    assert_tag_is_scoped_to_its_owner(&mut vm, &exported, &owner, tag);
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
    assert!(!vm.core.heap.is_live(owner_env));
    assert_eq!(vm.wasm_tag(&second, 0).unwrap(), tag);
    assert!(matches!(
        vm.core.heap.get(tag),
        Some(Cell::WasmTag { ty: 0, .. })
    ));
    assert_released_root_import_is_rejected(&mut vm, &imported, handle, &second);
    assert!(!vm.core.heap.is_live(tag));
}

/// The import name by which a memory import binds the exporting instance's memory.
fn owner_memory_import() -> quench_runtime::WasmImportName {
    quench_runtime::WasmImportName {
        index: 0,
        module: "owner".into(),
        name: "memory".into(),
    }
}

/// A module without functions whose only memory is `maximum`, optionally imported.
fn memory_owner_module(
    import: Option<quench_runtime::WasmImportName>,
    maximum: Option<u64>,
    shared: bool,
) -> quench_runtime::WasmModule {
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
}

/// Importing a memory with a mismatched sharing mode is a link error and leaves no root behind.
fn assert_memory_link_rejected(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    handle: quench_runtime::RootId,
) {
    let roots = vm.core.heap.root_count_for_test();
    assert!(
        vm.instantiate_wasm_module_with_imports(module, &[handle])
            .err()
            .unwrap()
            .wasm_link_error()
            .is_some()
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
}

/// Bytes written through the exporter's memory are visible to an importer.
fn assert_memory_bytes_visible_to_importer(
    vm: &mut Vm,
    memory: Value,
    second: &quench_runtime::WasmInstance,
) {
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
        vm.wasm_memory_bytes(vm.wasm_memory(second, 0).unwrap())
            .unwrap()[7],
        23
    );
}

fn assert_memory_import_roots(shared: bool) {
    let exported = memory_owner_module(None, Some(3), shared);
    let imported = memory_owner_module(Some(owner_memory_import()), Some(4), shared);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = vm.instantiate_wasm_module(&exported).unwrap();
    let owner_env = vm.root_value(owner.environment).unwrap();
    let memory = vm.wasm_memory(&owner, 0).unwrap();
    let handle = vm.root(memory);
    let mismatched = memory_owner_module(Some(owner_memory_import()), Some(4), !shared);
    assert_memory_link_rejected(&mut vm, &mismatched, handle);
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
    assert!(!vm.core.heap.is_live(owner_env));
    assert_wasm_memory_maximum(&vm, memory);
    assert_memory_bytes_visible_to_importer(&mut vm, memory, &second);
    assert_memory_link_rejected(&mut vm, &imported, handle);
    vm.release_root(second.environment);
    vm.collect_now(imported.residual());
    assert!(!vm.core.heap.is_live(memory));
}

#[test]
fn memory_import_roots_transfer_bytes_owner_without_retaining_exporter_environment() {
    assert_memory_import_roots(false);
    assert_memory_import_roots(true);
}

fn assert_wasm_memory_maximum(vm: &Vm, memory: Value) {
    assert!(matches!(
        vm.core.heap.get(memory),
        Some(Cell::WasmMemory { header, .. }) if header.ty.maximum == Some(3)
    ));
}

/// A module whose start function traps; its entry is only reachable through instantiation.
fn start_owner_module() -> quench_runtime::WasmModule {
    let function = quench_runtime::Engine::lower_wasm_i32_function(
        "start-owner",
        0,
        0,
        false,
        [Operator::Unreachable, Operator::End].into_iter().map(Ok),
    )
    .unwrap();
    assert!(function.module.clone().with_start(1).is_err());
    function.module.with_start(0).unwrap()
}

#[test]
fn failed_start_releases_instance_root_and_restores_shared_activation_owner() {
    let module = start_owner_module();
    let entry = module.function(0).unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let script = quench_runtime::Engine::specialize("0;", "start-owner.js").unwrap();
    vm.execute(&script).unwrap();
    let host_value = vm.core.heap.alloc_string("start-host-root".into());
    let host_root = vm.root(host_value);
    let roots = vm.core.heap.root_count_for_test();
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
        assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
        assert!(vm.call_stack.frames.is_empty());
        assert_eq!(vm.core.heap.root_count_for_test(), roots);
        vm.collect_now(&script);
        assert_eq!(vm.root_value(host_root), Some(host_value));
        assert!(vm.core.heap.is_string(host_value));
    }
    vm.release_root(host_root);
}

fn global_owner_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_definition::<EmptyOperators>(
        "global-owner",
        [],
        &quench_runtime::WasmTypes::default(),
        &[quench_runtime::WasmGlobal {
            initial: quench_runtime::WasmValue::ExternRef(Value::NULL).into(),
            mutable: true,
        }],
    )
    .unwrap()
}

fn global_importer_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_definition::<EmptyOperators>(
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
    .unwrap()
}

/// Storing a replacement payload into the shared global releases the old payload and
/// keeps the replacement alive for every importer; a rejected re-import leaves no root.
fn assert_replaced_global_payload_is_traced(
    vm: &mut Vm,
    importer: &quench_runtime::WasmModule,
    second: &quench_runtime::WasmInstance,
    binding: Value,
    payload: Value,
) {
    let replacement = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
    vm.wasm_global_store(binding, replacement).unwrap();
    vm.collect_now(importer.residual());
    assert!(!vm.core.heap.is_live(payload));
    assert!(vm.core.heap.is_live(replacement));
    let third_handle = vm.root(vm.wasm_global_binding(second, 0).unwrap());
    let third = vm
        .instantiate_wasm_module_with_imports(importer, &[third_handle])
        .unwrap();
    assert_eq!(vm.wasm_global_binding(&third, 0).unwrap(), binding);
    assert!(vm.release_root(third_handle));
    assert!(vm.release_root(second.environment));
    vm.collect_now(importer.residual());
    assert_eq!(
        vm.wasm_global(&third, 0).unwrap(),
        quench_runtime::WasmValue::ExternRef(replacement)
    );
    let roots = vm.core.heap.root_count_for_test();
    let error = vm
        .instantiate_wasm_module_with_imports(importer, &[third_handle])
        .err()
        .unwrap();
    assert!(error.wasm_link_error().is_some());
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    assert!(vm.release_root(third.environment));
    vm.collect_now(importer.residual());
    assert!(!vm.core.heap.is_live(binding));
    assert!(!vm.core.heap.is_live(replacement));
}

#[test]
fn global_import_roots_transfer_identity_and_trace_replaced_reference_payloads() {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = global_owner_module();
    let importer = global_importer_module();
    let first = vm.instantiate_wasm_module(&owner).unwrap();
    let first_env = vm.root_value(first.environment).unwrap();
    let binding = vm.wasm_global_binding(&first, 0).unwrap();
    let payload = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
    vm.wasm_global_store(binding, payload).unwrap();
    let handle = vm.root(binding);
    let second = vm
        .instantiate_wasm_module_with_imports(&importer, &[handle])
        .unwrap();
    assert_eq!(vm.wasm_global_binding(&second, 0).unwrap(), binding);
    assert!(vm.release_root(handle));
    assert!(vm.release_root(first.environment));
    vm.collect_now(importer.residual());
    assert!(!vm.core.heap.is_live(first_env));
    assert!(vm.core.heap.is_live(payload));
    assert_eq!(
        vm.wasm_global(&second, 0).unwrap(),
        quench_runtime::WasmValue::ExternRef(payload)
    );
    assert_replaced_global_payload_is_traced(&mut vm, &importer, &second, binding, payload);
}
