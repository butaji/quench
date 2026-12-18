use super::*;
use crate::Value;
use crate::bigint::JsBigInt;
use crate::heap::WasmMemoryHeader;
use crate::heap::element_arena::ElementArena;
use crate::heap::extras_arena::ExtrasArena;
use crate::wasm::memory::{LinearBytes, MemoryStorage};

/// An object with an extras record, in the arenas the test holds (declared before the cells).
fn object_with_extras(extras: &mut ExtrasArena, elements: &mut ElementArena) -> Object {
    let mut object = Object::new(Value::NULL);
    object.forbid_structured_transfer(extras, elements);
    object
}

fn array_buffer_cell(object: Object, bytes: BufferBytes) -> Cell {
    Cell::ArrayBuffer {
        object: Box::new(object),
        bytes,
        state: BufferState::Fixed,
    }
}

#[test]
fn wasm_memory_uses_shared_drop_lock() {
    let cell = Cell::WasmMemory {
        header: Box::new(WasmMemoryHeader {
            object: Object::new(Value::NULL),
            ty: wasmparser::MemoryType {
                memory64: false,
                shared: false,
                initial: 0,
                maximum: None,
                page_size_log2: None,
            },
        }),
        bytes: Rc::new(MemoryStorage::new(LinearBytes::heap(Vec::new()), false)),
        buffer: Value::UNDEFINED,
    };
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&cell).unwrap(),
        &SHARED_RC_DROP_LOCK
    ));
    assert!(cell_has_shared_rc_payload(&cell));
}

#[test]
fn wasm_object_module_uses_shared_drop_lock() {
    let module = crate::Engine::lower_wasm_i32_function(
        "rc_drop_test",
        0,
        0,
        false,
        [Ok(wasmparser::Operator::End)],
    )
    .unwrap()
    .module;
    let module_cell = Cell::WasmObject {
        object: Box::new(Object::new(Value::NULL)),
        slot: WasmObjectSlot::Module(Box::new(module)),
    };
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&module_cell).unwrap(),
        &SHARED_RC_DROP_LOCK
    ));
    assert!(cell_has_shared_rc_payload(&module_cell));
}

#[test]
fn wasm_object_instance_checks_extras() {
    let (mut extras, mut elements) = (ExtrasArena::default(), ElementArena::default());
    let plain = Cell::WasmObject {
        object: Box::new(Object::new(Value::NULL)),
        slot: WasmObjectSlot::Instance {
            exports: Value::NULL,
        },
    };
    assert!(cell_rc_drop_lock(&plain).is_none());
    assert!(!cell_has_shared_rc_payload(&plain));

    let with_extras = Cell::WasmObject {
        object: Box::new(object_with_extras(&mut extras, &mut elements)),
        slot: WasmObjectSlot::Instance {
            exports: Value::NULL,
        },
    };
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&with_extras).unwrap(),
        &SHARED_RC_DROP_LOCK
    ));
    assert!(cell_has_shared_rc_payload(&with_extras));
}

#[test]
fn array_buffer_uses_striped_lock_without_extras_and_shared_lock_with_extras() {
    let (mut extras, mut elements) = (ExtrasArena::default(), ElementArena::default());
    let bytes = BufferBytes::default();
    let expected_stripe = &RC_DROP_LOCKS[rc_drop_lock_index(bytes.as_ptr() as usize)];
    let shared_bytes = bytes.clone();
    let plain = array_buffer_cell(Object::new(Value::NULL), bytes);
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&plain).unwrap(),
        expected_stripe
    ));
    assert!(cell_has_shared_rc_payload(&plain));
    drop(shared_bytes);
    assert!(!cell_has_shared_rc_payload(&plain));

    let with_extras = array_buffer_cell(
        object_with_extras(&mut extras, &mut elements),
        BufferBytes::default(),
    );
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&with_extras).unwrap(),
        &SHARED_RC_DROP_LOCK
    ));
    assert!(cell_has_shared_rc_payload(&with_extras));
}

#[test]
fn object_bearing_cell_checks_extras() {
    let (mut extras, mut elements) = (ExtrasArena::default(), ElementArena::default());
    let plain = Cell::Date {
        milliseconds: 0.0,
        object: Box::new(Object::new(Value::NULL)),
    };
    assert!(cell_rc_drop_lock(&plain).is_none());
    assert!(!cell_has_shared_rc_payload(&plain));

    let with_extras = Cell::Date {
        milliseconds: 0.0,
        object: Box::new(object_with_extras(&mut extras, &mut elements)),
    };
    assert!(std::ptr::eq(
        cell_rc_drop_lock(&with_extras).unwrap(),
        &SHARED_RC_DROP_LOCK
    ));
    assert!(cell_has_shared_rc_payload(&with_extras));
}

#[test]
fn pure_cells_do_not_require_drop_lock() {
    let bigint = Cell::BigInt(JsBigInt::ZERO);
    let error = Cell::Error(String::new());
    assert!(cell_rc_drop_lock(&bigint).is_none());
    assert!(!cell_has_shared_rc_payload(&bigint));
    assert!(cell_rc_drop_lock(&error).is_none());
    assert!(!cell_has_shared_rc_payload(&error));
}
