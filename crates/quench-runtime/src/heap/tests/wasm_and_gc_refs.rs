//! Heap and collector tests: wasm and gc refs.

use super::*;

#[test]
fn wasm_gc_descriptor_is_the_last_traced_reference_word() {
    let mut heap = Heap::new();
    let bits = 0x7ffc_1234_5678_9abc;
    let value = heap.alloc(Cell::WasmBits64(bits));
    let external = heap.alloc(Cell::WasmExtern(value));
    let descriptor = heap.alloc(Cell::WasmBits64(!bits));
    let declarations = crate::WasmTypes::singletons_for_test(vec![i8_anyref_struct(true)]);
    let layout = declarations.layout(0).expect("a described struct layout");
    let mut stored = WasmGcFields::new(layout, 0, Some(descriptor)).unwrap();
    stored.put(
        layout,
        1,
        crate::wasm::gc::GcField::new(1, anyref_storage()).unwrap(),
        external.to_bits(),
    );
    assert!(matches!(stored.descriptor(), Some(found) if found == descriptor));
    let owner = heap.alloc_wasm_gc(WasmGcRecord::new(declarations, 0, stored));
    let root = heap.root(owner);
    heap.collect([]);
    assert!(heap.is_live(external));
    assert!(heap.is_live(descriptor));
    assert!(matches!(heap.get(value), Some(Cell::WasmBits64(actual)) if *actual == bits));
    assert!(heap.release_root(root));
    heap.collect([]);
    assert!(!heap.is_live(owner));
    assert!(!heap.is_live(external));
    assert!(!heap.is_live(descriptor));
}

#[test]
fn wasm_scalar_and_gc_fields_follow_the_shared_strong_root_lifecycle() {
    let mut heap = Heap::new();
    let bits = 0x7ffc_1234_5678_9abc;
    let value = heap.alloc(Cell::WasmBits64(bits));
    // This allocator test checks edges; module admission owns declaration validity. The struct is
    // a packed i8 then an anyref, so its reference word is the one edge the collector follows.
    let declarations = crate::WasmTypes::singletons_for_test(vec![i8_anyref_struct(false)]);
    let external = heap.alloc(Cell::WasmExtern(value));
    let layout = declarations.layout(0).expect("a struct layout");
    let mut stored = WasmGcFields::new(layout, 0, None).unwrap();
    stored.put(
        layout,
        1,
        crate::wasm::gc::GcField::new(1, anyref_storage()).unwrap(),
        external.to_bits(),
    );
    let owner = heap.alloc_wasm_gc(WasmGcRecord::new(declarations, 0, stored));
    let tag = heap.alloc(Cell::WasmTag {
        object: Box::new(plain_object()),
        declarations: crate::WasmTypes::default(),
        ty: 0,
    });
    let exception = heap.alloc(Cell::WasmException {
        tag,
        payload: Box::new(vec![owner]),
    });
    let root = heap.root(exception);
    heap.collect([]);
    assert!(heap.is_live(tag));
    assert!(heap.is_live(owner));
    assert!(matches!(heap.get(value), Some(Cell::WasmBits64(actual)) if *actual == bits));
    assert!(heap.release_root(root));
    heap.collect([]);
    assert!(!heap.is_live(value));
    assert!(!heap.is_live(owner));
    assert!(!heap.is_live(external));
    assert!(!heap.is_live(tag));
    assert!(!heap.is_live(exception));
}

#[test]
fn regexp_legacy_constructor_is_traced_through_live_instances() {
    let owners: [fn(Value) -> RegExpLegacyOwner; 2] =
        [RegExpLegacyOwner::Enabled, RegExpLegacyOwner::Disabled];
    for owner in owners {
        let mut heap = Heap::new();
        let constructor = heap.alloc_object(plain_object());
        let weak_constructor = heap.weak_handle(constructor).unwrap();
        let regexp = heap.alloc(Cell::RegExp {
            object: plain_object(),
            meta: Rc::new(crate::heap::RegExpMeta {
                source: "a".into(),
                flags: crate::vm::RegExpFlags::validated(""),
                legacy_constructor: owner(constructor),
                matcher: crate::heap::RegExpMatcher::compiled(Rc::new(
                    quench_regexp::Regex::with_flags("a", Default::default()).unwrap(),
                )),
            }),
        });
        let root = heap.root(regexp);
        heap.collect([]);
        assert_eq!(heap.weak_value(weak_constructor), Some(constructor));
        assert!(heap.release_root(root));
        heap.collect([]);
        assert!(heap.weak_value(weak_constructor).is_none());
        assert!(!heap.is_live(regexp));
    }
}
