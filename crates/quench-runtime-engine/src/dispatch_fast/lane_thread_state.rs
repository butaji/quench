//! Lane thread state: the native boundary and lane context words, the thread-local lane cells, the lane floor and the handler type.

use super::*;

const _: () = {
    use quench_runtime::staged::call_leaf::{
        LEAF_ARGC_AT, LEAF_CALL_AT, LEAF_CALLER_BASE_AT, LEAF_CALLER_REGISTERS_AT, LEAF_FORM_AT,
        LEAF_TARGET_AT,
    };
    assert!(std::mem::offset_of!(LeafCall, call) == LEAF_CALL_AT as usize);
    assert!(std::mem::offset_of!(LeafCall, caller_registers) == LEAF_CALLER_REGISTERS_AT as usize);
    assert!(std::mem::offset_of!(LeafCall, caller_base) == LEAF_CALLER_BASE_AT as usize);
    assert!(std::mem::offset_of!(LeafCall, target) == LEAF_TARGET_AT as usize);
    assert!(std::mem::offset_of!(LeafCall, argc) == LEAF_ARGC_AT as usize);
    assert!(std::mem::offset_of!(LeafCall, form) == LEAF_FORM_AT as usize);
};

pub(super) const NO_LEAF_CALL: LeafCall = LeafCall {
    call: std::ptr::null(),
    form: NOT_LEAF,
    argc: 0,
    caller_registers: Registers(std::ptr::null_mut()),
    caller_base: std::ptr::null(),
    target: std::ptr::null(),
    caller_program: None,
};

pub(super) const NO_FRAME_STORAGE: FrameStorage = FrameStorage {
    frame: usize::MAX,
    env: Value::DELETED,
    slots: std::ptr::null_mut(),
};

pub(super) const NO_OUTER_WALK: OuterWalk = OuterWalk {
    env: Value::DELETED,
    depth: 0,
    slots: std::ptr::null(),
};

/// A run's walks before any read found its storage.
pub(super) const NO_LANE_WALKS: LaneWalks = LaneWalks {
    outer: NO_OUTER_WALK,
    root_walk: NO_OUTER_WALK,
    frame_storage: NO_FRAME_STORAGE,
    instance_slots: (Value::DELETED, std::ptr::null()),
    outer_store: NO_OUTER_WALK,
};

/// Forgets the walks a run found from its running activation's environment, which changed or
/// whose storage a collection may have moved.
pub(super) fn forget_environment_walks(walks: &mut LaneWalks) {
    walks.outer = NO_OUTER_WALK;
    walks.root_walk = NO_OUTER_WALK;
    walks.outer_store = NO_OUTER_WALK;
}

/// A run's Wasm table state before any indirect call or signature read.
pub(super) const NO_WASM_RUN_TABLE: WasmRunTable = WasmRunTable {
    indirect: IndirectSlot::NONE,
    instance_address: (Value::DELETED.to_bits(), ProgramId::MAIN, 0),
    signatures: (ProgramId::MAIN, None),
};

/// A run whose lane bodies have made no call yet.
pub(super) const NO_CALLEE_LEAVE: CalleeLeave = CalleeLeave {
    callee_resume: std::ptr::null(),
    callee_entry: std::ptr::null(),
    callee_acc: Value::UNDEFINED,
    body_site: None,
    late_settled: std::ptr::null(),
};

/// The tag of a `LaneContext::capture` whose every dense slot a store may write directly:
/// its environment admits every direct store (`Vm::admits_every_direct_store`) and is in the
/// remembered set already, so a write needs no barrier until the next collection, which
/// retires the target that tagged it.
pub(crate) const CAPTURE_STORES: usize = 1;

const _: () = assert!(std::mem::align_of::<usize>() > CAPTURE_STORES);

/// A lane handler returns the next record for the lane loop, tagged with
/// [`EXIT_TAG`] when the general path must execute it. The carried state is
/// passed as scalars so every argument stays in a register; the context,
/// which hot handlers do not touch, is reached through [`LANE_CONTEXT`].
///
/// Handlers use the `rust-preserve-none` convention: every register is the caller's to save,
/// and a handler's caller is only the next handler's tail jump or the lane's entry, so the hot
/// handlers save none. Under the default convention six arguments left three scratch
/// registers, and a script call saved and restored six callee-saved ones on every record
/// (V8-v7 no-JIT, static production build, pinned, 3 interleaved runs, x86_64 4 vCPU,
/// 2026-11-01: Score DeltaBlue 1936 -> 2097, NavierStokes 4638 -> 4963, RayTrace 5083 -> 5348,
/// Richards within spread).
pub(crate) type Handler = extern "rust-preserve-none" fn(
    Registers,
    Ip,
    *mut u8,
    Slot<isize>,
    quench_runtime::value::IntegerEncoding,
    Slot<Value>,
    *mut LaneContext,
) -> Ip;

/// A plain `#[thread_local]` cell. `thread_local!` in this position-independent rlib reads
/// through a `__tls_get_addr` call that only the linker relaxes, so LLVM gave every handler
/// that reads the lane context a frame and spills; the executable's local-exec read below
/// is one load.
pub(super) struct TlsCell<T: Copy>(std::cell::Cell<T>);

impl<T: Copy> TlsCell<T> {
    #[inline(always)]
    pub(super) fn with<R>(&self, f: impl FnOnce(&std::cell::Cell<T>) -> R) -> R {
        f(&self.0)
    }
}

/// The context of this thread's running lane. A lane run never calls out, so runs nest
/// only through the general path, and each run restores the outer context when it returns.
#[thread_local]
pub(super) static LANE_CONTEXT: TlsCell<*mut ()> =
    TlsCell(std::cell::Cell::new(std::ptr::null_mut()));

/// The running lane's stack floor (`ExecutionInterrupt::floor_in_lane` of its VM): a taken
/// safepoint jump below it returns to the lane loop. The maximum address marks a due
/// collection or a termination request.
#[thread_local]
pub(super) static LANE_FLOOR: TlsCell<*const std::sync::atomic::AtomicUsize> =
    TlsCell(std::cell::Cell::new(std::ptr::null()));

/// The running lane's fuel (`LaneContext::fuel`), for the handlers that do not carry the
/// context and for `note_allocation`; null while no lane runs.
#[thread_local]
pub(super) static LANE_FUEL: TlsCell<*mut u32> =
    TlsCell(std::cell::Cell::new(std::ptr::null_mut()));

/// Backward jumps a lane run takes between two safepoint visits: the bound on how long a
/// termination request from another thread waits (it raises the floor, which the visit reads).
pub(super) const LANE_FUEL_BATCH: u32 = 4096;

/// A lane run's raised floor (`Vm::enter_lane_floor`): the VM's floor cell, and the cell and
/// floor of the run it nests in, which leaving restores.
pub(crate) struct LaneFloor {
    pub(crate) cell: *const std::sync::atomic::AtomicUsize,
    pub(crate) outer_cell: *const std::sync::atomic::AtomicUsize,
    pub(crate) outer_floor: usize,
}

/// Stack a lane run may use below its entry before a safepoint jump returns
/// to the lane loop; only reachable should a build not form sibling calls.
pub(super) const LANE_STACK_SLACK: usize = 64 * 1024;

/// The floor that sends the next safepoint jump through the slow path.
pub(super) const COLLECTION_DUE_FLOOR: usize =
    quench_runtime::execution_interrupt::LANE_FLOOR_RAISED;

/// Records are word aligned, so the low address bit is free to mark a lane
/// exit.
pub(super) const EXIT_TAG: usize = 1;

const _: () = assert!(std::mem::align_of::<LaneInstruction>() > EXIT_TAG);

#[quench_macros::ext(LaneRowDispatch)]
impl quench_runtime::vm::engine_types::LaneRow {
    /// The row's handler as the lane calls it.
    #[inline(always)]
    fn dispatch(self) -> Handler {
        // SAFETY: every `LaneRow` the engine builds holds a `Handler` (`lane_row!`).
        unsafe { std::mem::transmute::<*const (), Handler>(self.handler()) }
    }
}
