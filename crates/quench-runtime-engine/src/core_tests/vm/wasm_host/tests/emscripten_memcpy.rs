//! Wasm host import tests: emscripten memcpy.

use super::*;
use quench_runtime::heap::{WasmHostMemcpyTarget, WasmHostTarget};
use std::ops::Range;

#[path = "emscripten_memcpy/same_memory.rs"]
mod same_memory;

/// The signature of `_emscripten_memcpy_js(dest, src, num)`.
fn memcpy_signature() -> WasmSignature {
    WasmSignature {
        params: vec![WasmType::I32, WasmType::I32, WasmType::I32],
        results: vec![],
    }
}

/// A module whose function 1 calls its import 0, `_emscripten_memcpy_js`, with (7, 11, 13).
fn memcpy_caller(signature: &WasmSignature) -> quench_runtime::WasmModule {
    Engine::lower_wasm_module_with_imports(
        "compiled-emscripten-memcpy-import",
        [WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(WasmSignature {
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

/// Compiles `source` as an embedding host script named `name` and evaluates it.
fn evaluate_host(vm: &mut Vm, source: &str, name: &str) -> Value {
    let script = vm
        .compile_embedding_host_script(source, name, (0, 0))
        .unwrap();
    vm.evaluate_embedding_compiled_script(&script).unwrap()
}

/// The own property `name` of `object`.
fn export(vm: &mut Vm, object: Value, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(object, atom).unwrap()
}

/// The `bytes` of the typed array `view` at the indices in `range`.
fn view_bytes(vm: &mut Vm, view: Value, range: Range<usize>) -> Vec<u8> {
    range
        .map(|index| {
            vm.typed_array_get(view, index)
                .unwrap()
                .as_number()
                .unwrap() as u8
        })
        .collect()
}

/// A compiled VM whose script exports `helper`, the exact memcpy function over a lexical
/// `HEAPU8`, and `replacement`, the view it is meant to copy through.
fn memcpy_fixture() -> (Vm, Value, Value) {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let owner = Engine::specialize("void 0", "compiled-emscripten-memcpy-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let exports = evaluate_host(
        &mut vm,
        "(() => { var HEAPU8 = new Uint8Array(Array.from({length: 32}, (_, i) => i)); const replacement = new Uint8Array(Array.from({length: 32}, (_, i) => 100 + i)); return { helper: (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num), replacement }; })()",
        "compiled-emscripten-memcpy-helper.js",
    );
    // The helper and its replacement view are reached only through `exports` until the
    // test stores them; collections in between must keep them.
    let _exports_root = vm.root(exports);
    let helper = export(&mut vm, exports, "helper");
    let replacement = export(&mut vm, exports, "replacement");
    (vm, helper, replacement)
}

/// The environment and slot of the lexical view that the exact memcpy `helper` copies through.
fn memcpy_view_slot(vm: &Vm, helper: Value, signature: &WasmSignature) -> (Value, usize) {
    let FunctionRecord {
        kind: FunctionKind::User(program_id, function_id),
        env,
        ..
    } = vm.core.heap.function(helper).unwrap()
    else {
        panic!("helper should be a user function")
    };
    let helper_program = vm.program_state.programs.get(*program_id).unwrap();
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
    vm.emscripten_memcpy_view_capture(helper, signature)
        .expect("the exact helper and its lexical view should be recognized")
}

/// The import target that runs the exact memcpy `helper` through its captured view slot.
fn memcpy_target(helper: Value, view_environment: Value, view_slot: usize) -> WasmHostTarget {
    WasmHostTarget::JsEmscriptenMemcpy(Box::new(WasmHostMemcpyTarget {
        function: helper,
        view_environment,
        view_slot,
    }))
}

/// Instantiates `module` with `_emscripten_memcpy_js` bound to `target`.
fn instantiate_with_memcpy_import(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    target: WasmHostTarget,
    signature: WasmSignature,
) -> quench_runtime::WasmInstance {
    let imported = vm
        .create_wasm_host_function("_emscripten_memcpy_js", target, signature)
        .unwrap();
    let imported_root = vm.root(imported);
    vm.instantiate_wasm_module_with_imports(module, &[imported_root])
        .unwrap()
}

/// Replaces the `copyWithin` method of `view` with one that writes 99 at index 0.
fn replace_copy_within(vm: &mut Vm, view: Value) {
    let custom_method = evaluate_host(
        vm,
        "(function replacementCopyWithin() { this[0] = 99; return this; })",
        "compiled-emscripten-memcpy-custom-method.js",
    );
    vm.set_builtin_value_named(view, "copyWithin", custom_method)
        .unwrap();
}

/// A helper whose free `HEAPU8` is shadowed by a `with` object is not the exact helper: it
/// copies through the object's view, and the outer lexical view keeps its bytes.
fn assert_with_shadow_keeps_lexical_view(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    signature: WasmSignature,
) {
    let shadowed = evaluate_host(
        vm,
        "(() => { let HEAPU8 = new Uint8Array(Array.from({length: 32}, (_, i) => i)); const alternate = new Uint8Array(Array.from({length: 32}, (_, i) => 100 + i)); let helper; with ({ HEAPU8: alternate }) { helper = (dest, src, num) => HEAPU8.copyWithin(dest, src, src + num); } return { helper, HEAPU8, alternate }; })()",
        "compiled-emscripten-memcpy-with-shadow.js",
    );
    let shadowed_helper = export(vm, shadowed, "helper");
    let lexical_view = export(vm, shadowed, "HEAPU8");
    let alternate_view = export(vm, shadowed, "alternate");
    assert_eq!(
        vm.emscripten_memcpy_view_capture(shadowed_helper, &signature),
        None,
        "a with-shadowed free name must not specialize to an outer lexical slot"
    );
    let instance =
        instantiate_with_memcpy_import(vm, module, WasmHostTarget::Js(shadowed_helper), signature);
    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    assert_eq!(
        view_bytes(vm, alternate_view, 7..20),
        (111..124).map(|value| value as u8).collect::<Vec<_>>()
    );
    assert_eq!(
        view_bytes(vm, lexical_view, 7..20),
        (7..20).collect::<Vec<u8>>(),
        "the with object shadows the outer lexical HEAPU8"
    );
}

#[test]
fn compiled_emscripten_memcpy_import_reads_current_view_and_honors_method_replacement() {
    let signature = memcpy_signature();
    let module = memcpy_caller(&signature);
    let (mut vm, helper, replacement) = memcpy_fixture();
    let (view_environment, view_slot) = memcpy_view_slot(&vm, helper, &signature);
    let target = memcpy_target(helper, view_environment, view_slot);
    let instance = instantiate_with_memcpy_import(&mut vm, &module, target, signature.clone());

    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    let original = vm
        .heap
        .environment_slot(view_environment, view_slot)
        .unwrap();
    assert_eq!(
        view_bytes(&mut vm, original, 7..20),
        (11..24).collect::<Vec<u8>>()
    );

    *vm.core
        .heap
        .environment_slot_mut(view_environment, view_slot)
        .expect("captured HEAPU8 slot") = replacement;
    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    assert_eq!(
        view_bytes(&mut vm, replacement, 7..20),
        (111..124).map(|value| value as u8).collect::<Vec<_>>()
    );

    replace_copy_within(&mut vm, replacement);
    vm.invoke_wasm(&instance, 1, &[]).unwrap();
    assert_eq!(
        vm.typed_array_get(replacement, 0).unwrap().as_number(),
        Some(99.0)
    );
    assert_with_shadow_keeps_lexical_view(&mut vm, &module, signature);
    assert!(vm.host_frame_count() == 0);
    assert!(vm.call_stack.active_call_roots.is_empty());
}

/// The memory-copy helper is recognized by its shape, not its spelling: any names for the
/// parameters and the captured view, the same `view.copyWithin(a, b, b + n)` body. A body of
/// another shape is not.
#[test]
fn memory_copy_helper_is_recognized_by_shape_not_spelling() {
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let owner = Engine::specialize("void 0", "memory-copy-shape-owner.js").unwrap();
    vm.execute(&owner).unwrap();
    let signature = memcpy_signature();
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
