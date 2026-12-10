//! Erased host reads of the running lane: entry, element, geometry, Wasm memory, global and environment reads.

use super::*;

/// The VM's entry lookups of the running lane at the row's site `ip`, erased of its host so the
/// frame names no `H`: `field_entry` makes the one `kind` names. Runs no guest code.
#[derive(Clone, Copy)]
pub(super) struct EntryReads {
    pub(super) context: *mut (),
    pub(super) site: Ip,
}

impl EntryReads {
    /// The entry lookups of the running lane's `cx` at the row's site `ip`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext, ip: Ip) -> Self {
        Self {
            context: cx.cast(),
            site: ip,
        }
    }
}

/// The element steps of the running lane, erased of its host so the frame names no `H`: the
/// read and the store an element row's host path makes at its site `ip` (`row_index_read`,
/// `row_index_write`). Neither runs guest code; a refusal leaves to the row's miss.
#[derive(Clone, Copy)]
pub(in crate::dispatch_fast) struct ElementSteps {
    pub(super) context: *mut (),
    pub(super) site: Ip,
    pub(super) read: fn(*mut (), Ip, Value, Value) -> Option<Value>,
    pub(super) write: fn(*mut (), Ip, Value, Value, Value) -> bool,
}

impl ElementSteps {
    /// The element steps of the running lane's `cx` at the row's site `ip`.
    #[inline(always)]
    pub(in crate::dispatch_fast) fn of(cx: *mut LaneContext, ip: Ip) -> Self {
        Self {
            context: cx.cast(),
            site: ip,
            read: row_index_read,
            write: row_index_write,
        }
    }

    /// The element row's host read of `base[key]` at the steps' site (`PropertyFrame::index_get_host`):
    /// a read row runs it in its miss sibling (`get_index_miss_in_lane`), so its fast path makes no call.
    #[inline(always)]
    pub(in crate::dispatch_fast) fn index_get_host(self, base: Value, key: Value) -> Option<Value> {
        (self.read)(self.context, self.site, base, key)
    }
}

/// The VM's geometry and length reads of the running lane, erased of its host so the frame names
/// no `H`: the intrinsic geometry getter of a name on a receiver (`geometry_read_in_lane`), and the
/// `length` of a receiver that is no array or string (`length_read`). Neither runs guest code; a
/// refusal leaves to the row's miss.
#[derive(Clone, Copy)]
pub(super) struct GeometrySteps {
    pub(super) context: *mut (),
    pub(super) geometry: fn(*mut (), Value, u32) -> Option<Value>,
    pub(super) length: fn(*mut (), Value) -> Option<Value>,
}

impl GeometrySteps {
    /// The geometry steps of the running lane's `cx`.
    #[inline(always)]
    pub(super) fn of(cx: *mut LaneContext) -> Self {
        Self {
            context: cx.cast(),
            geometry: |context, base, atom| {
                geometry_read_in_lane(unsafe { vm(context.cast::<LaneContext>()) }, base, atom)
            },
            length: |context, base| length_read(unsafe { vm(context.cast::<LaneContext>()) }, base),
        }
    }
}

/// The proof span of an array a proved element row names (`dispatch_fast::proof_span`): the lane
/// context's bytes, the base register, its value, and whether a store writes it.
pub(super) type ElementSpan =
    unsafe fn(*mut u8, u16, Value, bool) -> Option<(std::ptr::NonNull<Value>, usize)>;

/// The lane context's resolver of a Wasm memory value for a generic memory row: the bytes of the
/// memory the value names, and whether its index is an i64 (`wasm_memory_of`).
#[derive(Clone, Copy)]
pub(super) struct WasmMemories {
    pub(super) context: *mut (),
    pub(super) resolve: unsafe fn(*mut (), Value) -> Option<(*mut u8, usize, bool)>,
    /// The page size (log2) of the memory a value names (`wasm_memory_page_bits_of`), which only a
    /// `memory.size` row reads.
    pub(super) page_bits: unsafe fn(*mut (), Value) -> Option<u32>,
}

/// `WasmMemories::resolve`: the bytes of the Wasm memory `value` names, as `direct_memory` gives
/// them, and whether its index type is i64. `None` where the memory is not addressed directly.
///
/// # Safety
/// `context` is the running lane's context.
pub(super) unsafe fn wasm_memory_of(
    context: *mut (),
    value: Value,
) -> Option<(*mut u8, usize, bool)> {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    let (bytes, length) = direct_memory(vm, value)?;
    let wide = vm.wasm_memory_index_type(value).ok()? == quench_runtime::WasmType::I64;
    Some((bytes, length, wide))
}

/// The page size (log2) of the Wasm memory `value` names (`Vm::wasm_memory_page_bits`).
///
/// # Safety
/// `context` is the running lane's context.
pub(super) unsafe fn wasm_memory_page_bits_of(context: *mut (), value: Value) -> Option<u32> {
    unsafe { vm(context.cast::<LaneContext>()) }.wasm_memory_page_bits(value)
}

/// A Wasm GC value row's step over the lane context and register file (`wasm_gc_in_lane`), one per
/// opcode.
pub(super) type GcValueStep =
    unsafe fn(*mut LaneContext, Registers, WideInstruction, super::super::Ip) -> Option<Value>;

/// The lane context's Wasm global rules for a staged instance-state row: the VM's load of the
/// global bound in a binding and its store (`wasm_global_load`, `wasm_global_store`).
#[derive(Clone, Copy)]
pub(super) struct WasmGlobals {
    pub(super) context: *mut (),
    pub(super) load: unsafe fn(*mut (), Value) -> Option<Value>,
    pub(super) store: unsafe fn(*mut (), Value, Value) -> bool,
    /// The running instance's slot a `WasmInstanceBinding` row reads (`wasm_instance_slot`).
    pub(super) instance_slot: unsafe fn(*mut (), u32) -> Option<Value>,
}

/// The lane context's heap callbacks for the vector rows (`Decoder::WasmVector`): the 16 bytes of a
/// vector cell, and a fresh vector cell of given bytes.
#[derive(Clone, Copy)]
pub(super) struct WasmVectors {
    pub(super) context: *mut (),
    pub(super) read: unsafe fn(*mut (), Value) -> Option<[u8; 16]>,
    pub(super) alloc: unsafe fn(*mut (), [u8; 16]) -> Option<Value>,
}

/// The running frame's captured environment for a staged environment row: the storage of its
/// slots, which `read` finds for a read and `write` for a store (it takes the environment's barrier).
#[derive(Clone, Copy)]
pub(super) struct EnvironmentReads {
    pub(super) context: *mut (),
    /// The register the record's window starts at (`staged::window_base`), 0 outside a window.
    pub(super) window: u16,
    pub(super) read:
        unsafe fn(*mut (), u16) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots>,
    pub(super) write:
        unsafe fn(*mut (), u16, u16) -> Option<*mut quench_runtime::tier_surface::EnvironmentSlots>,
    /// The value of one slot where `read` declines the whole storage (`environment_slot_read`): a
    /// function that captures selectively reads each slot its environment holds.
    pub(super) slot_read: unsafe fn(*mut (), u16) -> Option<Value>,
    /// The store of one slot where `write` declines the whole storage (`environment_slot_write`), which
    /// defines the binding over its dead zone where its last operand is set.
    pub(super) slot_write: unsafe fn(*mut (), u16, Value, bool) -> bool,
}

/// The lane context's iterator cleanup stack for an `IteratorCleanupPush`/`Pop` row (`iterator_push_in_lane`,
/// `iterator_pop_in_lane`), erased of its host so the frame names no `H`.
#[derive(Clone, Copy)]
pub(super) struct IteratorCleanups {
    pub(super) context: *mut (),
    pub(super) push: unsafe fn(*mut (), Register, Register),
    pub(super) pop: unsafe fn(*mut ()) -> bool,
}

/// A row's global-name store: the lane context and the record's own hint, which the store
/// writes through (`global_name_store`).
#[derive(Clone, Copy)]
pub(super) struct GlobalStore {
    pub(super) cx: *mut (),
    pub(super) hint: quench_runtime::vm::FieldCache,
    pub(super) store: unsafe fn(*mut (), quench_runtime::vm::FieldCache, u32, Value) -> bool,
}
