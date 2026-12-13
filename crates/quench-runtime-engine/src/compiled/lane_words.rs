//! The lane's frame and context words the compiled tiers read and write too: a frame's word at an index, the
//! running VM of a lane context, a capture's read and store views, a region's payload, an instance's direct
//! memory and a function's entry fill. Plain reads over the runtime's types, owned below both.
use crate::compiled_prelude::*;
use crate::compiled::lane_types::CAPTURE_STORES;
use quench_runtime::vm::engine_types::LaneContext;
use crate::compiled::Function;

/// The header word `index` (a `staged::frame` `CONTEXT_*`) of the window at `registers`: the words count
/// down from register 0, so `sub(index)` words below it.
///
/// # Safety
/// `registers` is a live window, with the frame's context words below it.
#[inline(always)]
pub(crate) unsafe fn frame_word(registers: *const Value, index: usize) -> u64 {
    // SAFETY: as the caller promises.
    unsafe { *registers.cast::<u64>().sub(index) }
}

/// Writes the header word `index` of the window at `registers` (`frame_word`).
///
/// # Safety
/// As `frame_word`, and the caller owns the window's header.
#[inline(always)]
pub(crate) unsafe fn set_frame_word(registers: *mut Value, index: usize, word: u64) {
    // SAFETY: as the caller promises.
    unsafe { *registers.cast::<u64>().sub(index) = word }
}

/// The registers of an activation of `function` that start initialized: those below its entry
/// liveness bound. A body whose frames a collection scans whole (`RegisterMasks::too_large_to_keep`)
/// keeps every register initialized, as its masks are not kept.
pub(crate) fn entry_fill(
    code: &quench_runtime::bytecode::ResidualProgram,
    function: &Function,
) -> u16 {
    if quench_runtime::compile::liveness::RegisterMasks::too_large_to_keep(function) {
        function.registers
    } else {
        code.entry_fill(function)
    }
}

/// SAFETY: the context outlives the lane run and no other reference to the
/// VM is live while a handler runs.
#[inline(always)]
pub(crate) unsafe fn vm<'a>(cx: *mut LaneContext) -> &'a mut Vm {
    unsafe { &mut *(*cx).vm }
}

/// The slots a `LaneContext::capture` reads, its tag cleared.
#[inline(always)]
pub(crate) fn capture_reads(capture: *const usize) -> *const usize {
    capture.map_addr(|address| address & !CAPTURE_STORES)
}

/// The slots a `LaneContext::capture` tagged `CAPTURE_STORES` lets a store write.
#[inline(always)]
pub(crate) fn capture_stores(capture: *const usize) -> Option<*const usize> {
    (capture.addr() & CAPTURE_STORES != 0).then(|| capture_reads(capture))
}

/// The dense slot view of the environment a `LaneContext::capture` names (`None` where it has
/// none), and whether that capture admits direct stores (`capture_stores`).
///
/// # Safety
/// `capture` is null or names a live environment's storage, which the caller keeps live.
#[inline(always)]
pub(crate) unsafe fn capture_view(capture: *const usize) -> (Option<(*const Value, usize)>, bool) {
    // SAFETY: as the caller promises.
    (
        unsafe {
            quench_runtime::tier_surface::EnvironmentSlots::native_storage_view(capture_reads(
                capture,
            ))
        },
        capture_stores(capture).is_some(),
    )
}

/// Names `payload`, the dispatch of the native loop region that runs on the activation of the lane
/// `context`, to the helpers its rows call (`region_call_in_lane`), and returns the one it replaces:
/// a region's calls run lane code that may enter regions of its own.
///
/// # Safety
/// `context` is the running lane's.
pub(crate) unsafe fn region_payload_in_lane(context: usize, payload: usize) -> usize {
    // SAFETY: the caller's contract.
    std::mem::replace(
        unsafe { &mut (*(context as *mut LaneContext)).region_payload },
        payload,
    )
}

/// The bytes of memory binding `binding` code addresses in place (`MemoryStorage::direct_view`).
pub(crate) fn direct_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)> {
    direct_memory_and_guard(vm, binding).map(|(bytes, _)| bytes)
}

/// `direct_memory` with the memory's guard reservation, read together.
pub(crate) fn direct_memory_and_guard(
    vm: &Vm,
    binding: Value,
) -> Option<((*mut u8, usize), Option<(*mut u8, usize)>)> {
    let Some(Cell::WasmMemory { bytes, .. }) = vm.heap_reads().get(binding) else {
        return None;
    };
    bytes.direct_view()
}
