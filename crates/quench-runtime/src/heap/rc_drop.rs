//! Dead cells a sweep worker hands to the collector thread, and the lock stripes that
//! serialize the release of reference-counted payloads two cells may share.

use super::{BufferBytes, Cell, Object, WasmObjectSlot};
use crate::wasm::WasmHostSignature;
use std::rc::Rc;
use std::sync::Mutex;

const RC_DROP_LOCK_STRIPES: usize = 64;

static SHARED_RC_DROP_LOCK: Mutex<()> = Mutex::new(());
static RC_DROP_LOCKS: [Mutex<()>; RC_DROP_LOCK_STRIPES] =
    [const { Mutex::new(()) }; RC_DROP_LOCK_STRIPES];

/// A dead cell moved from a sweep worker to the collector thread. Rc-bearing
/// cells are released by that owner after the sweep batch joins; the
/// destructor's lock is a safe fallback if a transfer cannot be completed.
pub(super) struct StoppedCellDrop(pub(super) Option<Cell>);

// SAFETY: a sweep worker only moves the detached Cell into this wrapper and
// reads an Rc allocation pointer to classify it. It does not clone, inspect or
// drop any Rc payload. The collector thread drops transferred cells after the
// sweep batch joins; the fallback Drop path serializes worker-side destruction.
unsafe impl Send for StoppedCellDrop {}

impl StoppedCellDrop {
    pub(super) fn drop_on_owner(mut self) {
        if let Some(cell) = self.0.take() {
            drop(cell);
        }
    }
}

impl Drop for StoppedCellDrop {
    fn drop(&mut self) {
        let Some(cell) = self.0.take() else {
            return;
        };
        let payload = classify_cell(&cell);
        let Some(lock) = payload.lock() else {
            drop(cell);
            return;
        };

        let guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if payload.is_shared() {
            drop(cell);
            drop(guard);
        } else {
            drop(guard);
            drop(cell);
        }
    }
}

enum DropPayload<'a> {
    Local,
    Shared,
    Buffer {
        bytes: &'a BufferBytes,
        has_extras: bool,
    },
    HostSignature(&'a Rc<WasmHostSignature>),
}

impl DropPayload<'_> {
    fn lock(&self) -> Option<&'static Mutex<()>> {
        match self {
            Self::Local => None,
            Self::Shared => Some(&SHARED_RC_DROP_LOCK),
            Self::Buffer { bytes, has_extras } => {
                Some(if *has_extras || bytes.holds_external_rc() {
                    &SHARED_RC_DROP_LOCK
                } else {
                    &RC_DROP_LOCKS[rc_drop_lock_index(bytes.as_ptr() as usize)]
                })
            }
            Self::HostSignature(signature) => {
                Some(&RC_DROP_LOCKS[rc_drop_lock_index(Rc::as_ptr(signature) as usize)])
            }
        }
    }

    fn is_shared(&self) -> bool {
        match self {
            Self::Local => false,
            Self::Shared => true,
            Self::Buffer { bytes, has_extras } => *has_extras || bytes.shares_memory(),
            Self::HostSignature(signature) => Rc::strong_count(signature) > 1,
        }
    }
}

fn object_payload(object: &Object) -> DropPayload<'static> {
    if object.has_extras() {
        DropPayload::Shared
    } else {
        DropPayload::Local
    }
}

fn wasm_object_payload(object: &Object, slot: &WasmObjectSlot) -> DropPayload<'static> {
    match slot {
        WasmObjectSlot::Module(_) => DropPayload::Shared,
        WasmObjectSlot::Instance { .. } => object_payload(object),
    }
}

fn classify_cell(cell: &Cell) -> DropPayload<'_> {
    use Cell::*;
    match cell {
        WasmGlobal { .. } | WasmInstance(_) | WasmTable { .. } => DropPayload::Shared,
        WasmTag { .. } | RegExp { .. } | WasmMemory { .. } => DropPayload::Shared,
        ArrayBuffer { object, bytes, .. } => DropPayload::Buffer {
            bytes,
            has_extras: object.has_extras(),
        },
        WasmHostFunction { signature, .. } => DropPayload::HostSignature(signature),
        WasmObject { object, slot } => wasm_object_payload(object, slot),
        TypedArray { object, .. } | DataView { object, .. } => object_payload(&object.object),
        Promise(promise) => object_payload(&promise.object),
        ShadowRealm { object, .. }
        | WeakMap { object, .. }
        | WeakSet { object, .. }
        | WeakRef { object, .. }
        | FinalizationRegistry { object, .. }
        | Proxy { object, .. }
        | Date { object, .. }
        | TemporalDuration { object, .. }
        | TemporalPlainDate { object, .. }
        | TemporalPlainDateTime { object, .. }
        | TemporalPlainMonthDay { object, .. }
        | TemporalPlainYearMonth { object, .. }
        | TemporalZonedDateTime { object, .. }
        | TemporalInstant { object, .. } => object_payload(object),
        WasmBits64(_) | WasmV128(_) | WasmExtern(_) | ExactInt64(_) | BigInt(_) | Error(_) => {
            DropPayload::Local
        }
        ArrayFromAsyncState(_)
        | AwaitState(_)
        | Coroutine(_)
        | BindingReference { .. }
        | AccessorPair { .. }
        | WasmException { .. }
        | WasmElements(_)
        | PromiseResolvingState { .. } => DropPayload::Local,
    }
}

pub(super) fn cell_rc_drop_lock(cell: &Cell) -> Option<&'static Mutex<()>> {
    classify_cell(cell).lock()
}

#[cfg(test)]
fn cell_has_shared_rc_payload(cell: &Cell) -> bool {
    classify_cell(cell).is_shared()
}

/// Cells are allocated 16-byte aligned, so an address's low bits carry nothing a stripe could use.
const RC_DROP_ADDRESS_ALIGN_BITS: u32 = 4;

fn rc_drop_lock_index(address: usize) -> usize {
    (address >> RC_DROP_ADDRESS_ALIGN_BITS) & (RC_DROP_LOCK_STRIPES - 1)
}

#[cfg(test)]
mod tests {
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
            shared: false,
            detached: false,
            max_byte_length: 0,
            resizable: false,
            immutable: false,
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
}
