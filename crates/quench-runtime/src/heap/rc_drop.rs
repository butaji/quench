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
#[path = "rc_drop/tests.rs"]
mod tests;
