//! dispatch_fast: frame memory and safepoints.
#![allow(unused_imports)]
use super::*;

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

pub(super) fn memory_view(vm: &Vm, binding: Value) -> MemoryView {
    direct_memory(vm, binding).map_or(MemoryView::NONE, |(bytes, len)| MemoryView::new(bytes, len))
}

/// The view of memory binding `binding`, reusing the run's last resolution.
#[inline(always)]
pub(super) fn resolve_memory(cx: *mut LaneContext, binding: Value) -> MemoryView {
    // SAFETY: handlers run with exclusive access to their context.
    let (resolved, view) = unsafe { (*cx).resolved };
    if resolved == binding {
        return view;
    }
    let view = memory_view(unsafe { vm(cx) }, binding);
    unsafe { (*cx).resolved = (binding, view) };
    view
}

/// The view behind `view`'s memory register in `registers`.
pub(crate) fn frame_memory_view(
    cx: *mut LaneContext,
    view: &LaneView,
    registers: Registers,
) -> MemoryView {
    // A lane run is all JavaScript or all Wasm (`LaneContext::script_calls`, `inline_calls`).
    // SAFETY: the context's program outlives the lane run.
    if unsafe { (*(*cx).code).kind } != quench_runtime::bytecode::ProgramKind::Wasm {
        return MemoryView::script(cx);
    }
    view.memory_register.map_or(MemoryView::NONE, |register| {
        resolve_memory(cx, registers.get(register))
    })
}

/// A taken safepoint jump whose fuel ran out (`script_fuel_out`): leave the lane when a
/// collection is due or termination requested, otherwise refill the fuel, credit the work
/// clock and dispatch the target from the lane loop,
/// which unwinds the stack, with the accumulator `acc` the jump carries
/// (`LaneContext::resumed_acc`): a loop head whose every edge carries a
/// register reads it there. Out of line, so a
/// safepoint's fast path neither loads the context nor saves registers.
#[cold]
#[inline(never)]
pub(super) fn safepoint_at(ip: Ip, target: Ip, acc: Slot<Value>) -> Ip {
    let cx = context_in_lane();
    // SAFETY: called only while a lane runs, from one of its handlers.
    if unsafe { vm(cx) }.collection_due()
        || unsafe { vm(cx) }
            .execution
            .interrupt
            .is_termination_requested()
    {
        // SAFETY: as above.
        unsafe { (*cx).fuel = 0 };
        return exit(ip);
    }
    // A crediting run counts every backward jump here; any other run takes a batch of
    // jumps before its next visit, and credits the work clock with the batch it spent.
    // SAFETY: as above.
    unsafe {
        if (*cx).backedges_left.is_some() {
            (*cx).fuel = 0;
        } else {
            (*cx).fuel = LANE_FUEL_BATCH;
            quench_runtime::clock::note_backedges(LANE_FUEL_BATCH);
        }
    }
    count_backedge(cx);
    // SAFETY: as above; the lane loop takes it before dispatching `target`.
    unsafe { (*cx).resumed_acc = acc };
    target
}

/// `safepoint_at` for a jump that writes `register` when taken.
#[cold]
#[inline(never)]
pub(super) fn safepoint_writing(
    r: Registers,
    ip: Ip,
    target: Ip,
    acc: Slot<Value>,
    register: u16,
    value: Value,
) -> Ip {
    let next = safepoint_at(ip, target, acc);
    if next == target {
        r.set(register, value);
    }
    next
}

/// The head record of a move pair followed by a jump (`(Move, Move, Jump)`, a `FUSED_CHAINS`
/// entry). The pair's two moves and the jump run as one record, whichever way the jump goes.
pub(super) fn move_pair_jump_handler() -> Handler {
    lane_frame::chain_row::<
        { quench_runtime::staged::MOVE_ROW },
        { quench_runtime::staged::MOVE_ROW },
        { quench_runtime::staged::JUMP_ROW },
        { quench_runtime::staged::NO_LINK },
        { quench_runtime::staged::FUSED_PLAIN },
    >()
}

/// Continue in `frame` at `pc`: the record the frame's function resumes at.
#[inline(always)]
pub(super) fn enter_frame_in_lane(cx: *mut LaneContext, frame: usize, pc: usize) -> Resumed {
    let (r, ip, view) = frame_state_in_lane(cx, frame, pc);
    // A frame call or return reached from an out-of-line path may nest rather than run as a
    // sibling, so a run of calls and returns with no backward jump between them grew the
    // stack until it overflowed (mandreel). Below the floor the lane loop dispatches the
    // record instead, from the frame state the context now holds.
    if script_below_floor(cx) {
        return Resumed::Exit(ip);
    }
    Resumed::At(r, ip, view)
}

/// Make `frame` the lane's running function, at the record of `pc`: its registers, that
/// record and the state its records start from.
#[inline(always)]
pub(super) fn frame_state_in_lane(
    cx: *mut LaneContext,
    frame: usize,
    pc: usize,
) -> (Registers, Ip, Carried) {
    let vm = unsafe { vm(cx) };
    let function = vm.frames[frame].function;
    let program = unsafe { (*cx).program };
    // The context's table holds the frame's program's views: a derived one is read there.
    // SAFETY: the table lives as long as its program entry.
    let derived = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view);
    let view_in_lane = match derived {
        Some(view) => view,
        #[cfg(feature = "lane")]
        None => derive_lane_view(vm, program, function),
        // Without the base JIT no host runs a lane: the derivation is left out of the build.
        #[cfg(not(feature = "lane"))]
        None => unreachable!("a host without the base JIT runs no lane"),
    };
    let base = view_in_lane.records();
    let r = Registers(vm.frames[frame].registers.as_mut_ptr());
    let view = install_running_frame(cx, vm, frame, view_in_lane, r);
    // SAFETY: the view has one record per instruction of the function, and
    // `pc` is the frame's validated resume point.
    let ip = unsafe { base.add(pc) };
    let view = Carried {
        memory: view,
        integers: quench_runtime::value::IntegerEncoding::TAG,
        acc: Slot::of(Value::UNDEFINED),
    };
    (r, ip, view)
}

/// The lane view of `function` when the program's table holds none yet: derived here, as every
/// entry derives it (`ahead_runner::view_in_lane`), once per function.
#[cfg(feature = "lane")]
#[cold]
#[inline(never)]
fn derive_lane_view<'a>(vm: &mut Vm, program: ProgramId, function: u32) -> &'a LaneView {
    if !vm.execution.runs_lane {
        unreachable!("a host that runs no lane has no lane frame");
    }
    let image = vm
        .programs
        .residual(program)
        .is_some_and(|code| vm.programs.ahead_images(program, code).is_some());
    let Some(view_in_lane) =
        vm.programs
            .view_in_lane(program, function, |code, constants, kind, live, sites| {
                crate::ahead_runner::view_in_lane(
                    vm, function, code, constants, kind, live, sites, image,
                )
            })
    else {
        unreachable!("an inline Wasm frame runs a function of its program");
    };
    // SAFETY: views live as long as their program entry.
    unsafe { &*view_in_lane }
}

/// Record `frame` as the lane's running frame over `view_in_lane`, with its registers `r`, and
/// return the memory view of its records.
#[inline]
fn install_running_frame(
    cx: *mut LaneContext,
    vm: &mut Vm,
    frame: usize,
    view_in_lane: &LaneView,
    r: Registers,
) -> MemoryView {
    let view = frame_memory_view(cx, view_in_lane, r);
    // The general path's register access names the active frame's register file.
    vm.active.registers = r.0;
    unsafe {
        (*cx).root = LaneRoot::Frame(frame);
        (*cx).registers = r;
        (*cx).base = view_in_lane.records();
        (*cx).memory = view;
        let this = vm.frame_lane_this(frame);
        note_lane_this(vm, this, || view_in_lane.this_rows);
        r.set_this(this);
        r.set_env(Value::DELETED);
        (*cx).registers.set_capture(std::ptr::null());
        (*cx).walks.outer = NO_OUTER_WALK;
        (*cx).walks.root_walk = NO_OUTER_WALK;
    }
    view
}

/// A function whose run-time address the lane plan prints (`LANEPLAN-ANCHOR`): less its
/// address in the symbol table, it is the executable's load bias, PIE or not.
#[inline(never)]
pub(super) fn plan_anchor_in_lane() {
    std::hint::black_box(());
}
