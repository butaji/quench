use super::*;
use crate::compiled::CompiledProgramOps1 as _;
use crate::compiled::WasmDriverVm as _;

#[test]
fn compiled_emscripten_memcpy_same_memory_direct_copy_matches_copy_within() {
    let module =
        compiled_emscripten_memcpy_memory_module("compiled-emscripten-memcpy-same-memory", vec![]);
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let (mut vm, memory) = same_memory_vm(interrupt.clone());
    let helper = same_memory_helper(&mut vm);
    let signature = WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![],
    };
    let (view, imported) = same_memory_import(&mut vm, helper, &signature);
    let (instance, program) = same_memory_instance(&mut vm, &module, imported, memory);
    let hits = same_memory_cases(&mut vm, &instance, memory, program);
    let original_view = same_memory_alternate(&mut vm, &instance, program, view, hits);
    same_memory_restore(
        &mut vm,
        &instance,
        memory,
        program,
        view,
        original_view,
        hits,
    );
    let fresh_view = same_memory_fresh(&mut vm, &instance, memory, program, view, hits);
    same_memory_custom(&mut vm, &instance, memory, program, fresh_view, hits);
    same_memory_tail(
        &mut vm, &interrupt, &module, program, imported, helper, &signature, view, memory, hits,
    );
}

fn same_memory_vm(interrupt: quench_runtime::ExecutionInterrupt) -> (Vm, Value) {
    let mut vm = Vm::new_with_execution_interrupt(quench_runtime::SystemHost, interrupt.clone());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    // Reads `WebAssembly`: the lazy namespace installs the prototype `memory.buffer` comes from.
    let owner = Engine::specialize(
        "void WebAssembly",
        "compiled-emscripten-memcpy-same-memory-owner.js",
    )
    .unwrap();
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
    vm.set_builtin_value_named(vm.core.realm.globals, "memory", memory)
        .unwrap();
    (vm, memory)
}

/// The page's `memcpy` helper over the global `memory`'s bytes.
fn same_memory_helper(vm: &mut Vm) -> Value {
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
    helper
}

fn same_memory_import(
    vm: &mut Vm,
    helper: Value,
    signature: &WasmSignature,
) -> ((Value, usize), Value) {
    let (view_environment, view_slot) = vm
        .emscripten_memcpy_view_capture(helper, signature)
        .expect("the canonical Emscripten helper should capture HEAPU8");
    let target = quench_runtime::heap::WasmHostTarget::JsEmscriptenMemcpy(Box::new(
        quench_runtime::heap::WasmHostMemcpyTarget {
            function: helper,
            view_environment,
            view_slot,
        },
    ));
    let imported = vm
        .create_wasm_host_function("_emscripten_memcpy_js", target, signature.clone())
        .unwrap();
    ((view_environment, view_slot), imported)
}

fn same_memory_instance(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    imported: Value,
    memory: Value,
) -> (quench_runtime::WasmInstance, quench_runtime::vm::ProgramId) {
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

    (instance, program)
}

fn same_memory_invoke_cases(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    cases: &[(i32, i32, i32)],
) {
    for &(dest, src, num) in cases {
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
}

fn same_memory_cases(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    program: quench_runtime::vm::ProgramId,
) -> u64 {
    let cases = [
        (7, 2, 10),
        (2, 7, 10),
        (-5, -12, 5),
        (3, 10, -4),
        (65_530, 65_530, 100),
        (i32::MIN, i32::MAX, i32::MAX),
        (i32::MAX, i32::MIN, i32::MIN),
    ];
    same_memory_invoke_cases(vm, instance, memory, &cases);
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    let hits = cases.len() as u64;
    assert_eq!(compiled.emscripten_memcpy_fast_path_hits(), hits);

    hits
}

fn same_memory_alternate(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    program: quench_runtime::vm::ProgramId,
    view: (Value, usize),
    hits: u64,
) -> Value {
    let (view_environment, view_slot) = view;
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
    *vm.core
        .heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = alternate_view;
    vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    )
    .unwrap();
    same_memory_alternate_checks(vm, alternate_view, program, hits);
    original_view
}

fn same_memory_alternate_checks(
    vm: &mut Vm,
    alternate_view: Value,
    program: quench_runtime::vm::ProgramId,
    hits: u64,
) {
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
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
}

fn same_memory_restore(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    program: quench_runtime::vm::ProgramId,
    view: (Value, usize),
    original_view: Value,
    hits: u64,
) {
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    let (view_environment, view_slot) = view;
    *vm.core
        .heap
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
}

fn same_memory_fresh(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    program: quench_runtime::vm::ProgramId,
    view: (Value, usize),
    hits: u64,
) -> Value {
    let (view_environment, view_slot) = view;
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
    *vm.core
        .heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = fresh_view;
    same_memory_fresh_read(vm, instance, memory, program, hits);
    fresh_view
}

fn same_memory_fresh_read(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    program: quench_runtime::vm::ProgramId,
    hits: u64,
) {
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    let before = reset_test_memory(vm, memory);
    let expected = memcpy_reference(before, 7, 2, 10);
    vm.invoke_wasm(
        &instance,
        1,
        &[WasmValue::I32(7), WasmValue::I32(2), WasmValue::I32(10)],
    )
    .unwrap();
    assert_eq!(read_test_memory(vm, memory), expected);
    assert_eq!(
        compiled.emscripten_memcpy_fast_path_hits(),
        hits + 1,
        "reloading a current full-memory view re-enables the fast path"
    );
}

fn same_memory_custom(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    memory: Value,
    program: quench_runtime::vm::ProgramId,
    fresh_view: Value,
    hits: u64,
) {
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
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
}

fn same_memory_tail(
    vm: &mut Vm,
    interrupt: &quench_runtime::ExecutionInterrupt,
    module: &quench_runtime::WasmModule,
    program: quench_runtime::vm::ProgramId,
    imported: Value,
    helper: Value,
    signature: &WasmSignature,
    view: (Value, usize),
    memory: Value,
    hits: u64,
) {
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert!(vm.call_stack.frames.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );

    same_memory_interrupted_import(
        vm, interrupt, module, program, imported, helper, signature, view, memory,
    );
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("diagnostic Wasm program");
    assert_eq!(compiled.emscripten_memcpy_fast_path_hits(), hits + 1);
}

fn same_memory_interrupted_import(
    vm: &mut Vm,
    interrupt: &quench_runtime::ExecutionInterrupt,
    module: &quench_runtime::WasmModule,
    program: quench_runtime::vm::ProgramId,
    imported: Value,
    helper: Value,
    signature: &WasmSignature,
    view: (Value, usize),
    memory: Value,
) {
    // The compiled-import boundary with cancellation already requested must
    // unwind the stack, roots, activation and realm state before copying.
    interrupt.request_termination();
    let error = vm
        .call_compiled_js_wasm_import(
            program,
            &module.program,
            imported,
            helper,
            Some(view),
            &signature,
            Value::UNDEFINED,
            &[],
            memory,
            std::ptr::null_mut(),
        )
        .unwrap_err();
    assert!(error.is_execution_terminated());
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
    assert!(vm.call_stack.frames.is_empty());
    assert_eq!(
        vm.program_state.active_program,
        quench_runtime::vm::ProgramId::MAIN
    );
}
