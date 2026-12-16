//! What the interpreter's staged frame reads beyond its registers: the constants, local slots and
//! capture slots a jump record or a capture row names; the frame answers each from the running lane.

use super::*;
use quench_runtime::bytecode::OperandRef;
use quench_runtime::bytecode::Operand;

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
    context: *mut LaneContext,
}

/// The capture slots past the running function's own, read by the lane's lookups.
#[derive(Clone, Copy)]
struct CaptureReads {
    context: *mut LaneContext,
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn of_jump(cx: *mut LaneContext, immediate: Option<Value>) -> Self {
        Self {
            constants: unsafe { (*cx).constants },
            immediate,
            locals: Some(LocalReads { context: cx }),
            captures: None,
        }
    }

    /// These reads with every constant operand answered by `immediate`: a record whose one constant
    /// the view folded into the record (`specialize_plain_operators`' int32 form).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn with_immediate(self, immediate: Value) -> Self {
        Self {
            immediate: Some(immediate),
            ..self
        }
    }

    /// The reads of a capture access of the running lane's `cx`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn of_captures(cx: *mut LaneContext) -> Self {
        Self {
            captures: Some(CaptureReads { context: cx }),
            ..Self::NONE
        }
    }

    /// The value of a constant or local operand. Inlined, as `capture`: a call here would take the
    /// address of the frame that holds these reads, which keeps the whole frame in memory and
    /// every handler that builds one would initialize it in full before its fast path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn word(&self, operand: Operand) -> Option<Value> {
        match operand.decode()? {
            // SAFETY: the run's program keeps its constants (`LaneContext::constants`).
            OperandRef::Constant(index) => self.immediate.or_else(|| {
                unsafe { &*self.constants }
                    .get(usize::from(index))
                    .copied()
            }),
            OperandRef::Local(slot) => {
                let LocalReads { context } = self.locals?;
                plain_local_operand(context, slot)
            }
            OperandRef::Register(_) | OperandRef::Field(_) => None,
        }
    }

    /// The capture `slot`, `depth` scopes out, or the root's projected binding where `root`:
    /// an environment's linked chain answers inline (`linked_capture`), so the common outer read
    /// makes no call; anything else is the lane's walk (`capture_slot_read`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn capture(&self, depth: u16, slot: u16, root: bool) -> Option<Value> {
        let CaptureReads { context } = self.captures?;
        // The function's own scope is the walk handler's (`capture_slot_read`): no call, so a row
        // whose read misses only tail-calls its miss and keeps no stack frame.
        if !root && depth == 0 {
            return None;
        }
        if !root {
            let env = unsafe { (*context).registers }.env();
            if !env.is_deleted()
                && let Some(value) = linked_capture(unsafe { vm(context) }, env, depth, slot)
            {
                return Some(value);
            }
        }
        capture_slot_read(context, depth, slot, root)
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
    if memo.env == env && memo.depth == depth {
        return read_outer_slot(cx, env, depth, memo.slots, slot);
    }
    if let Some(value) = linked_capture(vm, env, depth, slot) {
        // A chain linked once is `depth` hops: activations taking turns keep their links.
        return Some(value);
    }
    vm.link_capture_chain(env, depth);
    match vm.walked_capture_slots(env, false, depth) {
        Some((run, None)) => {
            let slots = vm.heap_reads().dense_environment_storage(run)?;
            read_outer_slot(cx, env, depth, slots, slot)
        }
        _ => linked_capture(vm, env, depth, slot),
    }
}

/// Reads capture `slot` from the dense `slots` of `env`, `depth` scopes out, and memoizes those
/// slots as the activation's outer walk (`LaneContext::outer`).
fn read_outer_slot(cx: *mut LaneContext, env: Value, depth: u16, slots: *const usize, slot: u16) -> Option<Value> {
    // SAFETY: as `OuterWalk`; no collection runs in the lane.
    let value = unsafe { quench_runtime::tier_surface::EnvironmentRuns::read_storage(slots, slot) }?;
    unsafe { (*cx).walks.outer = OuterWalk { env, depth, slots } };
    Some(value)
}

/// The environment the running lane activation's captures start at, depth 0 of its capture
/// records: a frame run's from its frame (`Vm::owner_capture_env`), as the general step finds it,
/// an activation's its own environment register.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn capture_origin(cx: *mut LaneContext) -> Option<Value> {
    let env = unsafe { (*cx).registers }.env();
    if env.is_deleted() {
        unsafe { vm(cx) }.owner_capture_env(VarOwner::Frame(unsafe { (*cx).frame() }), 0)
    } else {
        Some(env)
    }
}

/// The store of `value` to the capture `slot` `depth` scopes past the running function's own, as the
/// general step stores it (`Vm::store_capture`) where that store is direct: the VM's direct environment
/// store, which runs no guest code and takes the environment's barrier. A store from the environment the
/// run's last outer store admitted (`LaneWalks::outer_store`) writes its dense slot, as an activation's
/// own captures are stored (`CAPTURE_STORES`). The chain starts where the capture reads start it
/// (`read_capture_value`): a register file without an environment is the frame's own run, whose frame
/// holds its environment and captured flag. `false` where it declines (a binding in its dead zone, a
/// `with` or foreign scope), which the general step decides.
#[inline(never)]
pub(super) fn outer_capture_store(depth: u16, slot: u16, value: Value) -> bool {
    let cx = context_in_lane();
    let (env, captured) = store_environment(cx);
    let target = match outer_store_slots(cx, env, captured, depth) {
        // SAFETY: as `LaneWalks::outer_store`: the slots of a live environment this collection,
        // admitted and barriered; no collection runs in the lane. A slot in its dead zone or shared
        // with an owner declines the dense write, and the direct store decides.
        Ok(storage)
            if unsafe {
                quench_runtime::tier_surface::EnvironmentRuns::write_storage(
                    storage,
                    usize::from(slot),
                    value,
                )
            }
            .is_some() =>
        {
            return true;
        }
        Ok(_) => unsafe { vm(cx) }.environment_capture_env(env, captured, depth),
        Err(target) => target,
    };
    target.is_some_and(|target| direct_capture_store(cx, target, slot, value))
}

/// The environment a lane store starts its walk from, with the frame's captured flag: the
/// register's, or the frame's where the register holds none.
fn store_environment(cx: *mut LaneContext) -> (Value, bool) {
    let env = unsafe { (*cx).registers }.env();
    if env.is_deleted() {
        let frame = &unsafe { vm(cx) }.frames[unsafe { (*cx).frame() }];
        (frame.env, frame.captured)
    } else {
        (env, false)
    }
}

/// The slots a store `depth` scopes out from the environment `env` (with the frame's `captured`
/// flag) writes directly: the run's last admitted outer store (`LaneWalks::outer_store`), or the
/// target's, which that then remembers. `Err` with the target where it admits no direct write, or
/// none is reached.
fn outer_store_slots(
    cx: *mut LaneContext,
    env: Value,
    captured: bool,
    depth: u16,
) -> Result<*const usize, Option<Value>> {
    let memo = unsafe { (*cx).walks.outer_store };
    if memo.env == env && memo.depth == depth {
        return Ok(memo.slots);
    }
    let target = unsafe { vm(cx) }.environment_capture_env(env, captured, depth);
    let slots = target
        .and_then(|target| admitted_outer_store(cx, target))
        .ok_or(target)?;
    unsafe { (*cx).walks.outer_store = OuterWalk { env, depth, slots } };
    Ok(slots)
}

/// The slots of the function environment `target` when it admits every direct store, whose barrier
/// this takes once (as `Vm::target_capture` does for an activation's own).
fn admitted_outer_store(
    cx: *mut LaneContext,
    target: Value,
) -> Option<*const usize> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    if !vm.admits_every_direct_store(code, program, target) {
        return None;
    }
    vm.write_barrier(target);
    vm.heap_reads().environment_storage(target)
}

/// `Vm::direct_store_environment` of the running lane's program.
fn direct_capture_store(cx: *mut LaneContext, target: Value, slot: u16, value: Value) -> bool {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
    vm.direct_store_environment(code, program, target, slot, value)
}

/// The capture `slot` `depth` function environments past `env` (a register's, which the collector
/// keeps live), by the parent links of their runs (`EnvironmentRuns::link`) in this collection: `depth`
/// hops and an index, as the environment chain itself is laid out. `None` where a hop has no link of
/// this collection (a root environment, a sparse storage, a chain not yet linked) or the slot is not an
/// ordinary value: the walk decides.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn linked_capture(vm: &Vm, env: Value, depth: u16, slot: u16) -> Option<Value> {
    let heap = vm.heap_reads();
    let base = heap.environment_run_base();
    let mut run = heap.reachable_environment(env)?.slots;
    let epoch = heap.collection_epoch();
    for _ in 0..depth {
        // SAFETY: a live heap environment's run; no collection runs in the lane.
        run = unsafe { quench_runtime::tier_surface::EnvironmentRuns::linked_parent(base, run, epoch) }?;
    }
    let storage = base.wrapping_add(run.raw() as usize).cast::<usize>();
    // SAFETY: as above; the link names a live environment's storage in this collection.
    unsafe { quench_runtime::tier_surface::EnvironmentRuns::read_storage(storage, slot) }
}
