//! What the interpreter's staged frame reads beyond its registers: the constants, local slots and
//! capture slots a jump record or a capture row names; the frame answers each from the running lane.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bytecode::{Operand, OperandKind};

/// The reads a staged frame makes outside its registers, erased of the lane's host so the frame
/// names no `H`.
#[derive(Clone, Copy)]
pub(crate) struct Reads {
    /// The program's constants, which constant operands index (`LaneContext::constants`).
    constants: *const [Value],
    /// The record's own constant, which answers every constant operand where there is one.
    immediate: Option<Value>,
    locals: Option<LocalReads>,
    captures: Option<CaptureReads>,
}

/// The running function's plain local slots, read as the general loop reads them.
#[derive(Clone, Copy)]
struct LocalReads {
    context: *mut (),
    read: fn(*mut (), u16) -> Option<Value>,
}

/// The capture slots past the running function's own, read by the lane's lookups.
#[derive(Clone, Copy)]
struct CaptureReads {
    context: *mut (),
    read: fn(*mut (), u16, u16, bool) -> Option<Value>,
}

impl Reads {
    /// The reads of a frame that makes none: its operands are registers.
    pub(crate) const NONE: Self = Self {
        constants: &[],
        immediate: None,
        locals: None,
        captures: None,
    };

    /// The reads of a comparison jump of the running lane's `cx`, whose record holds `immediate`.
    #[inline(always)]
    pub(crate) fn of_jump(cx: *mut LaneContext, immediate: Option<Value>) -> Self {
        let context: *mut () = cx.cast();
        Self {
            constants: unsafe { (*cx).constants },
            immediate,
            locals: Some(LocalReads {
                context,
                read: |context, slot| plain_local_operand(context.cast::<LaneContext>(), slot),
            }),
            captures: None,
        }
    }

    /// These reads where no operand is a local (a record whose operand kinds the view fixed as
    /// registers and constants): the local arm answers none, so no row keeps its call.
    #[inline(always)]
    pub(crate) fn without_locals(self) -> Self {
        Self {
            locals: None,
            ..self
        }
    }

    /// These reads with every constant operand answered by `immediate`: a record whose one constant
    /// the view folded into the record (`specialize_plain_operators`' int32 form).
    #[inline(always)]
    pub(crate) fn with_immediate(self, immediate: Value) -> Self {
        Self {
            immediate: Some(immediate),
            ..self
        }
    }

    /// The reads of a capture access of the running lane's `cx`.
    #[inline(always)]
    pub(crate) fn of_captures(cx: *mut LaneContext) -> Self {
        Self {
            captures: Some(CaptureReads {
                context: cx.cast(),
                read: |context, depth, slot, root| {
                    capture_slot_read(context.cast::<LaneContext>(), depth, slot, root)
                },
            }),
            ..Self::NONE
        }
    }

    /// The value of a constant or local operand. Inlined, as `capture`: a call here would take the
    /// address of the frame that holds these reads, which keeps the whole frame in memory and
    /// every handler that builds one would initialize it in full before its fast path.
    #[inline(always)]
    pub(crate) fn word(&self, operand: Operand) -> Option<Value> {
        match operand.kind()? {
            // SAFETY: the run's program keeps its constants (`LaneContext::constants`).
            OperandKind::Constant => self.immediate.or_else(|| {
                unsafe { &*self.constants }
                    .get(usize::from(operand.payload()))
                    .copied()
            }),
            OperandKind::Local => {
                let LocalReads { context, read } = self.locals?;
                read(context, operand.payload())
            }
            OperandKind::Register | OperandKind::Field => None,
        }
    }

    /// The capture `slot`, `depth` scopes out, or the root's projected binding where `root`:
    /// an environment's linked chain answers inline (`linked_capture`), so the common outer read
    /// makes no call; anything else is the lane's walk (`capture_slot_read`).
    #[inline(always)]
    pub(crate) fn capture(&self, depth: u16, slot: u16, root: bool) -> Option<Value> {
        let CaptureReads { context, read } = self.captures?;
        // The function's own scope is the walk handler's (`capture_slot_read`): no call, so a row
        // whose read misses only tail-calls its miss and keeps no stack frame.
        if !root && depth == 0 {
            return None;
        }
        if !root {
            let cx = context.cast::<LaneContext>();
            let env = unsafe { (*cx).registers }.env();
            if !env.is_deleted()
                && let Some(value) = linked_capture(unsafe { vm(cx) }, env, depth, slot)
            {
                return Some(value);
            }
        }
        read(context, depth, slot, root)
    }
}

/// The capture `slot` past the running function's own scope that no linked chain answered
/// (`Reads::capture`), by the lane's own lookups, which run no guest code: a frame run's remembered walk, an activation's walk memo (`LaneContext::outer`)
/// or a new walk it then remembers; with `root`, the root environment's projected binding
/// (`projected_capture`). A read at the function's own scope is the walk handler's, which
/// also finds the function's dense slots (`LaneContext::capture`).
fn capture_slot_read(cx: *mut LaneContext, depth: u16, slot: u16, root: bool) -> Option<Value> {
    if root {
        return projected_capture(cx, depth, slot);
    }
    let vm = unsafe { vm(cx) };
    let env = unsafe { (*cx).registers }.env();
    if env.is_deleted() {
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        return vm.remembered_capture(frame.env, frame.captured, depth, slot);
    }
    // The walk is a fact of the activation's environment: proved once, then each read is a compare
    // and a load (the memo), never a walk per read.
    let memo = unsafe { (*cx).walks.outer };
    let slots = if memo.env == env && memo.depth == depth {
        memo.slots
    } else {
        vm.link_capture_chain(env, depth);
        match vm.walked_capture_slots(env, false, depth) {
            Some((slots, None)) => slots,
            _ => return linked_capture(vm, env, depth, slot),
        }
    };
    // SAFETY: as `OuterWalk`; no collection runs in the lane.
    let value = unsafe { &*slots }
        .dense()
        .and_then(|dense| dense.dense_plain(usize::from(slot)))?;
    unsafe { (*cx).walks.outer = OuterWalk { env, depth, slots } };
    Some(value)
}

/// The dense capture slots a frame's own run stores through, found once by its first store
/// (`frame_capture_in_lane`, which takes the barrier) and kept in the register file's capture word,
/// so later stores of the run write directly; `None` where the register file is not a frame's own
/// run (it has an environment) or the slots do not admit every direct store.
#[inline(never)]
pub(super) fn frame_capture_stores(registers: Registers) -> Option<*const usize> {
    if !registers.env().is_deleted() {
        return None;
    }
    let found = super::frame_capture_in_lane(context_in_lane())?;
    registers.set_capture(found);
    super::capture_stores(found)
}

/// The store of `value` to the capture `slot` `depth` scopes past the running function's own, as the
/// general step stores it (`Vm::store_capture`) where that store is direct: the VM's direct environment
/// store, which runs no guest code and takes the environment's barrier. `false` where it declines (a
/// binding in its dead zone, a `with` or foreign scope), which the general step decides. The chain
/// starts where the capture reads start it (`read_capture_value`): a register file without an
/// environment is the frame's own run, whose frame holds its environment and captured flag.
#[inline(never)]
pub(super) fn outer_capture_store(depth: u16, slot: u16, value: Value) -> bool {
    let cx = context_in_lane();
    let vm = unsafe { vm(cx) };
    let env = unsafe { (*cx).registers }.env();
    let (env, captured) = if env.is_deleted() {
        let frame = &vm.frames[unsafe { (*cx).frame() }];
        (frame.env, frame.captured)
    } else {
        (env, false)
    };
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    vm.environment_capture_env(env, captured, depth)
        .is_some_and(|target| vm.direct_store_environment(code, program, target, slot, value))
}

/// The capture `slot` `depth` function environments past `env` (a register's, which the collector
/// keeps live), by the parent links of their dense
/// storages (`EnvironmentSlots::link`) in this collection: `depth` hops and an index, as the environment
/// chain itself is laid out. `None` where a hop has no link of this collection (a root environment, a
/// sparse storage, a chain not yet linked) or the slot is not an ordinary value: the walk decides.
#[inline(always)]
fn linked_capture(vm: &Vm, env: Value, depth: u16, slot: u16) -> Option<Value> {
    let heap = vm.heap_reads();
    let mut storage = heap.reachable_environment(env)?.slots.dense_storage()?;
    let epoch = heap.collection_epoch();
    for _ in 0..depth {
        // SAFETY: a dense storage of a live heap environment; no collection runs in the lane.
        storage = unsafe {
            quench_runtime::tier_surface::EnvironmentSlots::linked_parent(storage, epoch)
        }?;
    }
    // SAFETY: as above; the link names a live environment's storage in this collection.
    unsafe { quench_runtime::tier_surface::EnvironmentSlots::read_storage(storage, slot) }
}
