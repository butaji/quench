//! Erased host reads of the running lane: entry, element, geometry, Wasm memory, global and environment reads.

use super::*;

/// The VM's entry lookups of the running lane at the row's site `ip`: `field_entry` makes the
/// one `kind` names. Runs no guest code.
#[derive(Clone, Copy)]
pub(super) struct EntryReads {
    pub(super) context: *mut LaneContext,
    pub(super) site: Ip,
}

impl EntryReads {
    /// The entry lookups of the running lane's `cx` at the row's site `ip`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn of(cx: *mut LaneContext, ip: Ip) -> Self {
        Self {
            context: cx,
            site: ip,
        }
    }
}

/// The VM's geometry and length reads of the running lane (`geometry_read_in_lane`, `length_read`).
#[derive(Clone, Copy)]
pub(super) struct GeometrySteps {
    pub(super) context: *mut LaneContext,
}

impl GeometrySteps {
    /// The geometry steps of the running lane's `cx`.
    #[inline]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self { context: cx }
    }
}

/// The lane context's resolver of a Wasm memory value for a generic memory row: the bytes of the
/// memory the value names, and whether its index is an i64 (`wasm_memory_of`).
#[derive(Clone, Copy)]
pub(super) struct WasmMemories {
    pub(super) context: *mut LaneContext,
}

/// The bytes of the Wasm memory `value` names, as `direct_memory` gives them, and whether its
/// index type is i64. `None` where the memory is not addressed directly.
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn wasm_memory_of(
    cx: *mut LaneContext,
    value: Value,
) -> Option<(*mut u8, usize, bool)> {
    let vm = unsafe { vm(cx) };
    let (bytes, length) = direct_memory(vm, value)?;
    let wide = vm.wasm_memory_index_type(value).ok()? == quench_runtime::WasmType::I64;
    Some((bytes, length, wide))
}

/// The page size (log2) of the Wasm memory `value` names (`Vm::wasm_memory_page_bits`).
///
/// # Safety
/// `cx` is the running lane's context.
pub(super) unsafe fn wasm_memory_page_bits_of(cx: *mut LaneContext, value: Value) -> Option<u32> {
    unsafe { vm(cx) }.wasm_memory_page_bits(value)
}

/// A Wasm GC value row's step over the lane context and register file (`wasm_gc_in_lane`), one per
/// opcode.
pub(super) type GcValueStep =
    unsafe fn(*mut LaneContext, Registers, WideInstruction, super::super::Ip) -> Option<Value>;

/// The lane context's Wasm global rules for a staged instance-state row (`wasm_global_load`,
/// `wasm_global_store`, `wasm_instance_slot`).
#[derive(Clone, Copy)]
pub(super) struct WasmGlobals {
    pub(super) context: *mut LaneContext,
}

/// The lane context's heap callbacks for the vector rows (`Decoder::WasmVector`).
#[derive(Clone, Copy)]
pub(super) struct WasmVectors {
    pub(super) context: *mut LaneContext,
}

/// The running frame's captured environment for a staged environment row.
#[derive(Clone, Copy)]
pub(super) struct EnvironmentReads {
    pub(super) context: *mut LaneContext,
    /// The register the record's window starts at (`staged::window_base`), 0 outside a window.
    pub(super) window: Register,
}

impl EnvironmentReads {
    /// The running frame's captured environment reads for window register base `window`.
    #[inline]
    pub(super) fn of(context: *mut LaneContext, window: Register) -> Self {
        Self { context, window }
    }
}

/// The lane context's iterator cleanup stack for an `IteratorCleanupPush`/`Pop` row.
#[derive(Clone, Copy)]
pub(super) struct IteratorCleanups {
    pub(super) context: *mut LaneContext,
}

/// A row's global-name store: the lane context and the record's own hint (`global_name_store`).
#[derive(Clone, Copy)]
pub(super) struct GlobalStore {
    pub(super) cx: *mut LaneContext,
    pub(super) hint: quench_runtime::vm::FieldCache,
}
