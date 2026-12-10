//! The bytes a cell owns beyond its slot, as the live payload census counts them.

use super::*;

/// The bytes a cell owns beyond its slot: its object's extra storage and its own payload.
#[inline]
pub(super) fn cell_bytes(cell: &Cell) -> usize {
    let object_extra_bytes = cell
        .object()
        .map_or(0, |object| object.allocated_extra_bytes());
    object_extra_bytes + external_payload_bytes(cell)
}

/// The payload of the cells whose bytes live outside their own record: the Wasm, Temporal,
/// buffer and table cells. The cells that own their bytes go on to `owned_payload_bytes`.
fn external_payload_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::WasmObject { .. }
        | Cell::ShadowRealm { .. }
        | Cell::PromiseResolvingState { .. }
        | Cell::TemporalDuration { .. }
        | Cell::TemporalInstant { .. }
        | Cell::TypedArray { .. }
        | Cell::DataView { .. }
        | Cell::WeakRef { .. }
        | Cell::FinalizationRegistry { .. }
        | Cell::Proxy { .. }
        | Cell::ArrayFromAsyncState(_)
        | Cell::AwaitState(_)
        | Cell::WasmBits64(_)
        | Cell::WasmInstance(_)
        | Cell::WasmV128(_)
        | Cell::WasmExtern(_)
        | Cell::AccessorPair { .. }
        | Cell::WasmTag { .. }
        | Cell::WasmGlobal { .. }
        | Cell::BindingReference { .. } => 0,
        Cell::WasmHostFunction { .. } | Cell::WasmException { .. } => {
            Heap::cell_payload_bytes(cell)
        }
        _ => calendar_and_buffer_bytes(cell),
    }
}

/// The payload of the Temporal calendars and the buffers and tables that hold their bytes
/// outside the cell; the other cells go on to `owned_payload_bytes`.
fn calendar_and_buffer_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::TemporalZonedDateTime {
            instant, calendar, ..
        } => instant.time_zone.capacity() + calendar.capacity(),
        Cell::TemporalPlainDate { calendar, .. } => calendar.capacity(),
        Cell::TemporalPlainDateTime { calendar, .. } => calendar.capacity(),
        Cell::TemporalPlainMonthDay { calendar, .. }
        | Cell::TemporalPlainYearMonth { calendar, .. } => calendar.capacity(),
        Cell::WasmElements(elements) => elements.capacity() * size_of::<Value>(),
        Cell::WasmTable { elements, .. } => elements.external_bytes(),
        Cell::ArrayBuffer { bytes, .. } => bytes.capacity(),
        Cell::WasmMemory { bytes, .. } => bytes.capacity(),
        _ => owned_payload_bytes(cell),
    }
}

/// The payload of the cells that own their bytes, which `external_payload_bytes` leaves; the
/// other cells own none beyond their slot.
fn owned_payload_bytes(cell: &Cell) -> usize {
    match cell {
        Cell::WeakMap { entries, .. } => entries.allocated_bytes(),
        Cell::WeakSet { entries, .. } => entries.allocated_bytes(),
        Cell::BigInt(value) => value.spilled_bytes(),
        Cell::Error(value) => value.capacity(),
        Cell::Promise(promise) => size_of::<PromiseCell>() + promise.record.reaction_heap_bytes(),
        Cell::Coroutine(state) => state.payload_bytes(),
        Cell::RegExp { meta, .. } => meta.source.capacity(),
        _ => 0,
    }
}
