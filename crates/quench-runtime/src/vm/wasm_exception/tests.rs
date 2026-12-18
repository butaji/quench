use super::*;

/// `new WebAssembly.Tag` reads its descriptor's parameter types; an unknown one, or a
/// descriptor that is no object, is a TypeError.
#[test]
fn constructed_tags_read_their_parameter_types() {
    let source = r#"
        new WebAssembly.Tag({ parameters: ['i32', 'i64', 'f32', 'f64', 'v128', 'externref', 'anyfunc'] });
        for (const descriptor of [{ parameters: ['none'] }, 1]) {
            let typed = true;
            try { new WebAssembly.Tag(descriptor); } catch (error) { typed = !(error instanceof TypeError); }
            if (typed) throw 'an invalid descriptor was accepted';
        }
    "#;
    let program = crate::Engine::specialize(source, "tag.js").unwrap();
    crate::Runtime::new(crate::test_host::TestHost::default())
        .execute(&program)
        .unwrap();
}

/// A new exception of a tag with one i64 parameter, thrown with a 64-bit payload: its tag, payload
/// and exception values.
fn new_wasm_exception(vm: &mut Vm) -> (Value, Value, Value) {
    let declarations = crate::WasmTypes::from_functions([wasmparser::FuncType::new(
        [wasmparser::ValType::I64],
        [],
    )]);
    let tag = vm.heap.alloc(Cell::WasmTag {
        object: Box::new(crate::heap::Object::new(Value::NULL)),
        declarations,
        ty: 0,
    });
    let bits = vm.heap.alloc(Cell::WasmBits64(0x7ffc_1234_5678_9abc));
    let exception = vm.wasm_exception_new(tag, vec![bits]).unwrap();
    (tag, bits, exception)
}

#[test]
fn exception_transport_keeps_identity_and_owned_payload_through_gc() {
    let mut vm = Vm::new(crate::SystemHost);
    let (tag, bits, exception) = new_wasm_exception(&mut vm);
    let handle = vm.root(exception);
    vm.heap.collect([exception]);
    assert!(vm.heap.is_live(tag));
    assert!(vm.heap.is_live(bits));
    let thrown = vm.wasm_throw_ref(exception);
    assert_eq!(thrown.wasm_exception(), Some(exception));
    assert_eq!(thrown.thrown_value(), Some(exception));
    assert_eq!(thrown.wasm_trap(), None);
    vm.release_root(handle);
    vm.heap.collect([]);
    assert!(!vm.heap.is_live(exception));
    assert!(!vm.heap.is_live(tag));
    assert!(!vm.heap.is_live(bits));
}

#[test]
fn exception_transport_classifies_throws_and_admits_only_exception_references() {
    let mut vm = Vm::new(crate::SystemHost);
    let (_, _, exception) = new_wasm_exception(&mut vm);
    let handle = vm.root(exception);
    assert_eq!(
        vm.wasm_throw_ref(exception).wasm_exception(),
        Some(exception)
    );
    // Transport category follows the throwing operation, not payload shape.
    assert_eq!(
        JsError::thrown(exception, "JS throw".into()).wasm_exception(),
        None
    );
    assert_eq!(
        vm.wasm_throw_ref(Value::NULL).wasm_trap(),
        Some(crate::WasmTrap::NullExceptionReference)
    );
    for (heap, admitted) in [
        (wasmparser::AbstractHeapType::Exn, true),
        (wasmparser::AbstractHeapType::Any, false),
        (wasmparser::AbstractHeapType::Eq, false),
    ] {
        let ty = crate::WasmType::Reference {
            kind: crate::WasmReferenceKind::Internal(heap),
            nullable: false,
        };
        assert_eq!(vm.decode_wasm_value(exception, ty).is_ok(), admitted);
    }
    vm.release_root(handle);
}
