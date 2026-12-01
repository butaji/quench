//! Wasm host import tests: emscripten memcpy.

use super::*;

#[test]
fn compiled_emscripten_memcpy_import_reads_current_view_and_honors_method_replacement() {
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![],
    };
    let module = Engine::lower_wasm_module_with_imports(
        "compiled-emscripten-memcpy-import",
        [WasmFunctionBody {
            ty: crate::WasmCallableType::Embedded(WasmSignature {
                params: vec![],
                results: vec![],
            }),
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
        &crate::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[WasmFunctionImport {
            exact: false,
            ty: crate::WasmCallableType::Embedded(signature.clone()),
            name: WasmImportName {
                index: 0,
                module: "env".into(),
                name: "_emscripten_memcpy_js".into(),
            },
        }],
    )
    .unwrap();

    let mut vm = Vm::new(crate::SystemHost);
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-emscripten-memcpy-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let script = vm
        .compile_embedding_host_script(
            "(() => { var HEAPU8 = new Uint8Array(Array.from({length: 32}, (_, i) => i)); const replacement = new Uint8Array(Array.from({length: 32}, (_, i) => 100 + i)); return { helper: (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num), replacement }; })()",
            "compiled-emscripten-memcpy-helper.js",
            (0, 0),
        )
        .unwrap();
    let exports = vm.evaluate_embedding_compiled_script(&script).unwrap();
    // The helper and its replacement view are reached only through `exports` until the
    // test stores them; collections in between must keep them.
    let _exports_root = vm.root(exports);
    let helper_atom = vm.intern_atom("helper");
    let helper = vm.own_property(exports, helper_atom).unwrap();
    let replacement_atom = vm.intern_atom("replacement");
    let replacement = vm.own_property(exports, replacement_atom).unwrap();
    let FunctionRecord {
        kind: FunctionKind::User(program_id, function_id),
        env,
        ..
    } = vm.heap.function(helper).unwrap()
    else {
        panic!("helper should be a user function")
    };
    let helper_program = vm.programs.get(*program_id).unwrap();
    let helper_metadata = &helper_program.function(*function_id as usize);
    let helper_source = helper_metadata.source_span.map(|span| {
        &helper_program.source.as_ref().unwrap().text[span.start as usize..span.end as usize]
    });
    assert_eq!(
        helper_source,
        Some("(dest, src, num) => HEAPU8.copyWithin(dest, src, src + num)"),
        "the source span used for exact-body recognition"
    );
    let view_atom = helper_program
        .atoms
        .iter()
        .position(|atom| atom == "HEAPU8")
        .unwrap() as u32;
    assert!(
        vm.outer_environment_binding(*env, view_atom).is_some(),
        "the helper closure should expose its HEAPU8 lexical binding"
    );
    let (view_environment, view_slot) = vm
        .emscripten_memcpy_view_capture(helper, &signature)
        .expect("the exact helper and its lexical view should be recognized");
    let target = crate::heap::WasmHostTarget::JsEmscriptenMemcpy(Box::new(
        crate::heap::WasmHostMemcpyTarget {
            function: helper,
            view_environment,
            view_slot,
        },
    ));
    let imported = vm
        .create_wasm_host_function("_emscripten_memcpy_js", target, signature.clone())
        .unwrap();
    let imported_root = vm.root(imported);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root])
        .unwrap();

    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    let original = vm
        .heap
        .environment_slot(view_environment, view_slot)
        .unwrap();
    assert_eq!(
        (7..20)
            .map(|index| vm
                .typed_array_get(original, index)
                .unwrap()
                .as_number()
                .unwrap() as u8)
            .collect::<Vec<_>>(),
        (11..24).collect::<Vec<_>>()
    );

    *vm.heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = replacement;
    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    assert_eq!(
        (7..20)
            .map(|index| vm
                .typed_array_get(replacement, index)
                .unwrap()
                .as_number()
                .unwrap() as u8)
            .collect::<Vec<_>>(),
        (111..124).map(|value| value as u8).collect::<Vec<_>>()
    );

    let custom_method = vm
        .compile_embedding_host_script(
            "(function replacementCopyWithin() { this[0] = 99; return this; })",
            "compiled-emscripten-memcpy-custom-method.js",
            (0, 0),
        )
        .unwrap();
    let custom_method = vm
        .evaluate_embedding_compiled_script(&custom_method)
        .unwrap();
    vm.set_builtin_value_named(replacement, "copyWithin", custom_method)
        .unwrap();
    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    assert_eq!(
        vm.typed_array_get(replacement, 0).unwrap().as_number(),
        Some(99.0)
    );

    let shadowed = vm
        .compile_embedding_host_script(
            "(() => { let HEAPU8 = new Uint8Array(Array.from({length: 32}, (_, i) => i)); const alternate = new Uint8Array(Array.from({length: 32}, (_, i) => 100 + i)); let helper; with ({ HEAPU8: alternate }) { helper = (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num); } return { helper, HEAPU8, alternate }; })()",
            "compiled-emscripten-memcpy-with-shadow.js",
            (0, 0),
        )
        .unwrap();
    let shadowed = vm.evaluate_embedding_compiled_script(&shadowed).unwrap();
    let shadowed_helper = vm.own_property(shadowed, helper_atom).unwrap();
    let lexical_view_atom = vm.intern_atom("HEAPU8");
    let lexical_view = vm.own_property(shadowed, lexical_view_atom).unwrap();
    let alternate_atom = vm.intern_atom("alternate");
    let alternate_view = vm.own_property(shadowed, alternate_atom).unwrap();
    assert_eq!(
        vm.emscripten_memcpy_view_capture(shadowed_helper, &signature),
        None,
        "a with-shadowed free name must not specialize to an outer lexical slot"
    );
    let shadowed_import = vm
        .create_wasm_host_function(
            "_emscripten_memcpy_js",
            crate::heap::WasmHostTarget::Js(shadowed_helper),
            signature,
        )
        .unwrap();
    let shadowed_root = vm.root(shadowed_import);
    let shadowed_instance = vm
        .instantiate_wasm_module_with_imports(&module, &[shadowed_root])
        .unwrap();
    vm.invoke_wasm(&shadowed_instance, 1, &[]).unwrap();
    assert_eq!(
        (7..20)
            .map(|index| vm
                .typed_array_get(alternate_view, index)
                .unwrap()
                .as_number()
                .unwrap() as u8)
            .collect::<Vec<_>>(),
        (111..124).map(|value| value as u8).collect::<Vec<_>>()
    );
    assert_eq!(
        (7..20)
            .map(|index| vm
                .typed_array_get(lexical_view, index)
                .unwrap()
                .as_number()
                .unwrap() as u8)
            .collect::<Vec<_>>(),
        (7..20).collect::<Vec<_>>(),
        "the with object shadows the outer lexical HEAPU8"
    );
    assert!(vm.host_frame_count() == 0);
    assert!(vm.active_call_roots.is_empty());
}

#[test]
fn compiled_emscripten_memcpy_same_memory_direct_copy_matches_copy_within() {
    let module =
        compiled_emscripten_memcpy_memory_module("compiled-emscripten-memcpy-same-memory", vec![]);
    let interrupt = crate::ExecutionInterrupt::default();
    let mut vm = Vm::new_with_execution_interrupt(crate::SystemHost, interrupt.clone());
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    let owner =
        Engine::specialize("void 0", "compiled-emscripten-memcpy-same-memory-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let memory = vm
        .alloc_wasm_memory(wasmparser::MemoryType {
            initial: 1,
            maximum: Some(2),
            memory64: false,
            shared: false,
            page_size_log2: None,
        })
        .unwrap();
    vm.set_builtin_value_named(vm.realm.globals, "memory", memory)
        .unwrap();
    let helper_script = vm
        .compile_embedding_host_script(
            "(() => { let HEAPU8 = new Uint8Array(memory.buffer); return (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num); })()",
            "compiled-emscripten-memcpy-same-memory-helper.js",
            (0, 0),
        )
        .unwrap();
    let helper = vm
        .evaluate_embedding_compiled_script(&helper_script)
        .unwrap();
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![],
    };
    let (view_environment, view_slot) = vm
        .emscripten_memcpy_view_capture(helper, &signature)
        .expect("the canonical Emscripten helper should capture HEAPU8");
    let target = crate::heap::WasmHostTarget::JsEmscriptenMemcpy(Box::new(
        crate::heap::WasmHostMemcpyTarget {
            function: helper,
            view_environment,
            view_slot,
        },
    ));
    let imported = vm
        .create_wasm_host_function("_emscripten_memcpy_js", target, signature.clone())
        .unwrap();
    let imported_root = vm.root(imported);
    let memory_root = vm.root(memory);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[imported_root, memory_root])
        .unwrap();
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered Wasm program");
    let environment = vm
        .root_value(instance.environment)
        .expect("live Wasm instance environment");
    assert!(vm.install_compiled_diagnostics_for_test(program, environment));

    let cases = [
        (7, 2, 10),
        (2, 7, 10),
        (-5, -12, 5),
        (3, 10, -4),
        (65_530, 65_530, 100),
        (i32::MIN, i32::MAX, i32::MAX),
        (i32::MAX, i32::MIN, i32::MIN),
    ];
    let invoke_cases = |vm: &mut Vm| {
        for &(dest, src, num) in &cases {
            let before = reset_test_memory(vm, memory);
            let expected = memcpy_reference(before, dest, src, num);
            vm.invoke_wasm(
                &instance,
                1,
                &[
                    WasmValue::I32(dest),
                    WasmValue::I32(src),
                    WasmValue::I32(num),
                ],
            )
            .unwrap();
            assert_eq!(
                read_test_memory(vm, memory),
                expected,
                "{dest}, {src}, {num}"
            );
        }
    };
    invoke_cases(&mut vm);
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    let hits = cases.len() as u64;
    assert_eq!(compiled.emscripten_memcpy_fast_path_hits(), hits);

    let original_view = vm
        .heap
        .environment_slot(view_environment, view_slot)
        .expect("captured HEAPU8 slot");
    let alternate_script = vm
        .compile_embedding_host_script(
            "new Uint8Array(Array.from({length: 64}, (_, i) => i))",
            "compiled-emscripten-memcpy-alternate-view.js",
            (0, 0),
        )
        .unwrap();
    let alternate_view = vm
        .evaluate_embedding_compiled_script(&alternate_script)
        .unwrap();
    *vm.heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = alternate_view;
    vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    )
    .unwrap();
    assert_eq!(
        (7..17)
            .map(|index| vm
                .typed_array_get(alternate_view, index)
                .unwrap()
                .as_number()
                .unwrap() as u8)
            .collect::<Vec<_>>(),
        (2..12).collect::<Vec<_>>(),
        "an alternate ArrayBuffer must retain ordinary typed-array behavior"
    );
    assert_eq!(
        compiled.emscripten_memcpy_fast_path_hits(),
        hits,
        "an alternate buffer must not enter the same-memory fast path"
    );

    *vm.heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = original_view;
    assert_eq!(vm.wasm_memory_grow(memory, 1).unwrap(), Some(1));
    // Existing JS behavior decides whether a stale/detached view throws.
    // In either case, it must never be treated as the current memory view.
    let _ = vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    );
    assert_eq!(
        compiled.emscripten_memcpy_fast_path_hits(),
        hits,
        "a stale view after memory growth must fall back"
    );

    let fresh_view_script = vm
        .compile_embedding_host_script(
            "new Uint8Array(memory.buffer)",
            "compiled-emscripten-memcpy-fresh-view.js",
            (0, 0),
        )
        .unwrap();
    let fresh_view = vm
        .evaluate_embedding_compiled_script(&fresh_view_script)
        .unwrap();
    *vm.heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = fresh_view;
    let before = reset_test_memory(&mut vm, memory);
    let expected = memcpy_reference(before, 7, 2, 10);
    vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    )
    .unwrap();
    assert_eq!(read_test_memory(&vm, memory), expected);
    assert_eq!(
        compiled.emscripten_memcpy_fast_path_hits(),
        hits + 1,
        "reloading a current full-memory view re-enables the fast path"
    );

    let custom_method_script = vm
        .compile_embedding_host_script(
            "(function replacementCopyWithin() { this[0] = 99; return this; })",
            "compiled-emscripten-memcpy-current-memory-custom-method.js",
            (0, 0),
        )
        .unwrap();
    let custom_method = vm
        .evaluate_embedding_compiled_script(&custom_method_script)
        .unwrap();
    vm.set_builtin_value_named(fresh_view, "copyWithin", custom_method)
        .unwrap();
    vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    )
    .unwrap();
    assert_eq!(vm.wasm_memory_bytes(memory).unwrap()[0], 99);
    assert_eq!(
        compiled.emscripten_memcpy_fast_path_hits(),
        hits + 1,
        "a replaced method must be re-read and use the JS fallback"
    );
    assert!(vm.host_frame_count() == 0);
    assert!(vm.active_call_roots.is_empty());
    assert!(vm.frames.is_empty());
    assert_eq!(vm.active_program, crate::vm::ProgramId::MAIN);

    // The compiled-import boundary with cancellation already requested must
    // unwind the stack, roots, activation and realm state before copying.
    interrupt.request_termination();
    let error = vm
        .call_compiled_js_wasm_import(
            program,
            &module.program,
            imported,
            helper,
            Some((view_environment, view_slot)),
            &signature,
            Value::UNDEFINED,
            &[],
            memory,
            std::ptr::null_mut(),
        )
        .unwrap_err();
    assert!(error.is_execution_terminated());
    assert!(vm.host_frame_count() == 0);
    assert!(vm.active_call_roots.is_empty());
    assert!(vm.frames.is_empty());
    assert_eq!(vm.active_program, crate::vm::ProgramId::MAIN);
    assert_eq!(compiled.emscripten_memcpy_fast_path_hits(), hits + 1);
}

/// The memory-copy helper is recognized by its shape, not its spelling: any names for the
/// parameters and the captured view, the same `view.copyWithin(a, b, b + n)` body. A body of
/// another shape is not.
#[test]
fn memory_copy_helper_is_recognized_by_shape_not_spelling() {
    let mut vm = Vm::new(crate::SystemHost);
    let owner = Engine::specialize("void 0", "memory-copy-shape-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![],
    };
    let mut helper = |source: &str| {
        let script = vm
            .compile_embedding_host_script(source, "memory-copy-shape.js", (0, 0))
            .unwrap();
        let helper = vm.evaluate_embedding_compiled_script(&script).unwrap();
        vm.emscripten_memcpy_view_capture(helper, &signature)
            .is_some()
    };
    assert!(helper(
        "(() => { let HEAPU8 = new Uint8Array(64); return (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num); })()"
    ));
    assert!(helper(
        "(() => { let bytes = new Uint8Array(64); return (to, from, count) => bytes.copyWithin(to, from, from + count); })()"
    ));
    assert!(helper(
        "(() => { let bytes = new Uint8Array(64); return function (a, b, n) { return bytes.copyWithin(a, b, b + n); }; })()"
    ));
    assert!(!helper(
        "(() => { let bytes = new Uint8Array(64); return (a, b, n) => bytes.copyWithin(a, b, n); })()"
    ));
    assert!(!helper(
        "(() => { let bytes = new Uint8Array(64); return (a, b, n) => bytes.copyWithin(b, a, a + n); })()"
    ));
    assert!(!helper(
        "(() => { let bytes = new Uint8Array(64); return (a, b, n) => bytes.fill(a, b, b + n); })()"
    ));
}
