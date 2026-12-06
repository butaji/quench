//! Wasm host import tests: js imports.

use super::*;

#[test]
fn typed_host_imports_lease_roots_restore_native_guards_and_release_signature_owner() {
    let signature = echo_signature();
    let module = echo_owner_module(&signature);
    let mut vm = Vm::new(EchoHost::default());
    assert_external_conversions(&mut vm);
    let function = vm
        .create_wasm_host_function(
            "echo",
            quench_runtime::heap::WasmHostTarget::Host(WasmHostFunctionId(0)),
            signature,
        )
        .unwrap();
    let Some(FunctionRecord { env, .. }) = vm.core.heap.function(function) else {
        panic!()
    };
    let descriptor = *env;
    let function_root = vm.root(function);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[function_root])
        .unwrap();
    assert_eq!(vm.wasm_function(&instance, 0).unwrap(), function);
    assert!(vm.release_root(function_root));
    vm.collect_now(module.residual());
    assert!(vm.core.heap.is_live(descriptor));
    let payload = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
    let payload_root = vm.root(payload);
    let args = echo_args(payload, function);
    assert_every_export_echoes(&mut vm, &instance, &module, &args);
    assert!(vm.release_root(payload_root));
    assert!(vm.release_root(instance.environment));
    vm.collect_now(module.residual());
    for value in [payload, function, descriptor] {
        assert!(!vm.core.heap.is_live(value));
    }
}

/// The module of the echo host import: each defined function forwards its parameters to the
/// import and then returns the import's result.
fn echo_owner_module(signature: &WasmSignature) -> quench_runtime::WasmModule {
    Engine::lower_wasm_module_with_imports(
        "host-lease-owner",
        [
            Operator::Call { function_index: 0 },
            Operator::ReturnCall { function_index: 0 },
        ]
        .map(|call| WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            locals: vec![],
            operators: (0..signature.params.len() as u32)
                .map(|local_index| Operator::LocalGet { local_index })
                .chain([call, Operator::End])
                .map(Ok),
        }),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            name: WasmImportName {
                index: 0,
                module: "host".into(),
                name: "echo".into(),
            },
        }],
    )
    .unwrap()
}

/// Rust embedding inputs are not representable by Wast's opaque host tokens: each number
/// converts to an i31 reference exactly when it is an immediate, and back to itself.
fn assert_external_conversions(vm: &mut Vm) {
    for (number, immediate) in [
        (f64::from(quench_runtime::wasm::i31::SIGNED_MIN), true),
        (f64::from(quench_runtime::wasm::i31::SIGNED_MAX), true),
        (
            f64::from(quench_runtime::wasm::i31::SIGNED_MIN) - 1.0,
            false,
        ),
        (
            f64::from(quench_runtime::wasm::i31::SIGNED_MAX) + 1.0,
            false,
        ),
        (-1.0, true),
        (0.0, true),
        (-0.0, false),
        (1.5, false),
        (f64::INFINITY, false),
        (f64::NAN, false),
    ] {
        let external = Value::number(number);
        let internal = vm.wasm_external_conversion(
            quench_runtime::wasm::reference::ExternalConversion::Internalize,
            external,
        );
        assert_eq!(
            quench_runtime::wasm::i31::bits(internal).is_some(),
            immediate
        );
        assert_eq!(vm.wasm_external_value(internal), external);
    }
}

/// One argument of each value family, with the payload, function and i31 references of the test.
fn echo_args(payload: Value, function: Value) -> [WasmValue; 6] {
    [
        WasmValue::ExternRef(payload),
        WasmValue::I64(i64::MIN),
        WasmValue::F64((-0.0_f64).to_bits()),
        WasmValue::FuncRef(function),
        WasmValue::V128(u128::from_le_bytes(
            [0xff; quench_runtime::wasm::V128_BYTES],
        )),
        WasmValue::GcRef(Value::integer(quench_runtime::wasm::i31::I31_MASK)),
    ]
}

/// Every defined export of `module` echoes `args`, and every call that the arguments or the
/// host's replies make wrong is rejected with the roots and the VM state unchanged.
fn assert_every_export_echoes(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    module: &quench_runtime::WasmModule,
    args: &[WasmValue; 6],
) {
    let count = vm.core.heap.root_count_for_test();
    for function_index in (0..module.signatures.function_count() as u32)
        .filter(|&index| module.signatures.defined_index(index).is_some())
    {
        assert_null_references_rejected(vm, instance, function_index, args, count);
        assert_echoes(vm, instance, function_index, args);
        let mut wrong_family = *args;
        wrong_family[args.len() - 1] = WasmValue::ExternRef(Value::NULL);
        assert!(
            vm.invoke_wasm_values(instance, function_index, &wrong_family)
                .is_err()
        );
        assert_eq!(vm.core.heap.root_count_for_test(), count);
        assert_expired_references_released(vm, count);
        assert_host_replies_rejected(vm, instance, function_index, args, count);
        vm.host_as::<EchoHost>().reply = Reply::Echo;
        assert_echoes(vm, instance, function_index, args);
    }
}

/// Calling `function_index` with `args` returns them unchanged.
fn assert_echoes(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    function_index: u32,
    args: &[WasmValue; 6],
) {
    assert_eq!(
        vm.invoke_wasm_values(instance, function_index, args)
            .unwrap(),
        *args
    );
}

/// Each reference argument replaced by null is rejected, and the call changes no roots.
fn assert_null_references_rejected(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    function_index: u32,
    args: &[WasmValue; 6],
    count: usize,
) {
    for (index, value) in args.iter().enumerate() {
        let null = match value {
            WasmValue::ExternRef(_) => WasmValue::ExternRef(Value::NULL),
            WasmValue::FuncRef(_) => WasmValue::FuncRef(Value::NULL),
            _ => continue,
        };
        let mut invalid = *args;
        invalid[index] = null;
        assert!(
            vm.invoke_wasm_values(instance, function_index, &invalid)
                .is_err()
        );
        assert_eq!(vm.core.heap.root_count_for_test(), count);
    }
}

/// The references the host echoed on the last call are no longer rooted.
fn assert_expired_references_released(vm: &mut Vm, count: usize) {
    let expired = vm.host_ref::<EchoHost>().expired.unwrap();
    assert!(vm.root_value(expired).is_none());
    assert!(
        vm.root_value(vm.host_ref::<EchoHost>().expired_gc.unwrap())
            .is_none()
    );
    assert_eq!(vm.core.heap.root_count_for_test(), count);
}

/// Each reply that makes the host's answer wrong is rejected, and the VM state is restored.
fn assert_host_replies_rejected(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    function_index: u32,
    args: &[WasmValue; 6],
    count: usize,
) {
    for reply in [
        Reply::StaleReference,
        Reply::WrongType,
        Reply::NullReference,
        Reply::WrongArity,
        Reply::Error,
    ] {
        vm.host_as::<EchoHost>().reply = reply;
        assert!(
            vm.invoke_wasm_values(instance, function_index, args)
                .is_err()
        );
        assert_eq!(vm.core.heap.root_count_for_test(), count);
        assert!(vm.host_frame_count() == 0);
        assert!(vm.call_stack.active_call_roots.is_empty());
        assert_eq!(vm.program_state.active_program, ProgramId::MAIN);
    }
}

/// The signature of the echoed host import.
fn echo_signature() -> WasmSignature {
    let signature = WasmSignature {
        params: vec![
            WasmType::EXTERN,
            WasmType::I64,
            WasmType::F64,
            WasmType::FUNC,
            WasmType::V128,
            WasmType::Reference {
                kind: quench_runtime::WasmReferenceKind::Internal(
                    wasmparser::AbstractHeapType::Any,
                ),
                nullable: true,
            },
        ],
        results: vec![
            WasmType::EXTERN,
            WasmType::I64,
            WasmType::F64,
            WasmType::FUNC,
            WasmType::V128,
            WasmType::Reference {
                kind: quench_runtime::WasmReferenceKind::Internal(
                    wasmparser::AbstractHeapType::Any,
                ),
                nullable: true,
            },
        ],
    };
    signature
}

/// A module whose function 1 calls the import `_emscripten_memcpy_js` of `signature` with the
/// arguments (7, 11, 13) and returns its result.
fn inline_arguments_module(signature: &WasmSignature) -> quench_runtime::WasmModule {
    let body_signature = WasmSignature {
        params: vec![],
        results: vec![WasmType::I32],
    };
    Engine::lower_wasm_module_with_imports(
        "compiled-js-import-inline-arguments",
        [WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(body_signature),
            locals: vec![],
            operators: [
                Operator::I32Const { value: 7 },
                Operator::I32Const { value: 11 },
                Operator::I32Const { value: 13 },
                Operator::Call { function_index: 0 },
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(signature.clone()),
            name: WasmImportName {
                index: 0,
                module: "env".into(),
                name: "_emscripten_memcpy_js".into(),
            },
        }],
    )
    .unwrap()
}

#[test]
fn compiled_js_import_converts_inline_arguments_and_result() {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![WasmType::I32],
    };
    let module = inline_arguments_module(&signature);
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-js-import-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let helper = vm
        .compile_embedding_host_script(
            "(dest,src,num)=>dest*10000+src*100+num",
            "compiled-js-import-helper.js",
            (0, 0),
        )
        .unwrap();
    let target = vm.evaluate_embedding_compiled_script(&helper).unwrap();
    let imported = vm
        .create_wasm_host_function(
            "_emscripten_memcpy_js",
            quench_runtime::heap::WasmHostTarget::Js(target),
            signature,
        )
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(WasmValue::I32(71_113))
    );
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );
}

#[test]
fn compiled_js_import_keeps_opaque_caller_boundary() {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![WasmType::I32],
    };
    let module = compiled_js_import_module("compiled-js-import-opaque-caller", signature.clone());
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-js-import-caller-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let helper = vm
        .compile_embedding_host_script(
            "(function imported(){ return imported.caller === null ? 1 : 0; })",
            "compiled-js-import-caller.js",
            (0, 0),
        )
        .unwrap();
    let target = vm.evaluate_embedding_compiled_script(&helper).unwrap();
    let imported = vm
        .create_wasm_host_function(
            "jsImport",
            quench_runtime::heap::WasmHostTarget::Js(target),
            signature,
        )
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(WasmValue::I32(1))
    );
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );
}

#[test]
fn compiled_js_import_preserves_strict_undefined_receiver() {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![WasmType::I32],
    };
    let module = compiled_js_import_module("compiled-js-import-strict-receiver", signature.clone());
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-js-import-strict-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let helper = vm
        .compile_embedding_host_script(
            "(function imported(){ 'use strict'; return this === undefined ? 1 : 0; })",
            "compiled-js-import-strict.js",
            (0, 0),
        )
        .unwrap();
    let target = vm.evaluate_embedding_compiled_script(&helper).unwrap();
    let imported = vm
        .create_wasm_host_function(
            "jsImport",
            quench_runtime::heap::WasmHostTarget::Js(target),
            signature,
        )
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();

    assert_eq!(
        vm.invoke_wasm(&instance, 1, &[]).unwrap(),
        Some(WasmValue::I32(1))
    );
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );
}

#[test]
fn compiled_js_import_throw_after_collection_restores_roots_and_vm_state() {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![WasmType::I32],
    };
    let module = compiled_js_import_module("compiled-js-import-throw-gc", signature.clone());
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-js-import-throw-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let gc = vm.native_value(Native::CollectGarbage);
    vm.set_builtin_value_named(vm.core.realm.globals, "gc", gc)
        .unwrap();
    let (target, marker) = throwing_gc_target(&mut vm);
    let imported = vm
        .create_wasm_host_function(
            "jsImport",
            quench_runtime::heap::WasmHostTarget::Js(target),
            signature,
        )
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();
    let roots_before = vm.core.heap.root_count_for_test();
    let realm_before = vm.core.realm.globals;

    let error = vm.invoke_wasm(&instance, 1, &[]).unwrap_err();

    assert_eq!(error.thrown_value(), Some(marker));
    assert_eq!(vm.core.heap.root_count_for_test(), roots_before);
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );
    assert_eq!(vm.core.realm.globals, realm_before);
    assert!(vm.core.heap.is_live(target));
    assert!(vm.core.heap.is_live(marker));
}

/// An imported function that collects garbage and then throws its `marker` object, which it
/// keeps as its own property. Returns the function and the marker.
fn throwing_gc_target(vm: &mut Vm) -> (Value, Value) {
    let helper = vm
        .compile_embedding_host_script(
            "(() => { const marker = {}; const imported = function imported(){ gc(); throw marker; }; imported.marker = marker; return imported; })()",
            "compiled-js-import-throw.js",
            (0, 0),
        )
        .unwrap();
    let target = vm.evaluate_embedding_compiled_script(&helper).unwrap();
    let marker_atom = vm.intern_atom("marker");
    let marker = vm
        .own_property(target, marker_atom)
        .expect("the imported target retains its thrown marker");
    (target, marker)
}
