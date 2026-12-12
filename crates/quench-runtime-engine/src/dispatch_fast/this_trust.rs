//! dispatch_fast: this trust.
#![allow(unused_imports)]
use super::*;

/// Odd multiplier that spreads a callee's function index over the noted slots.
const NOTED_SLOT_MIX: usize = 0x9E37;

/// Whether a leaf of `form` runs with its receiver bound (`THIS_LEAF`, `CONTEXT_LEAF`).
#[inline(always)]
pub(super) const fn leaf_binds_this(form: LeafForm) -> bool {
    quench_runtime::staged::call_leaf::binds_this(form)
}

/// The `LaneStack::noted` entry of a link address and callee function.
#[inline(always)]
pub(super) fn noted_slot(address: usize, function: u32) -> usize {
    ((address >> 1) ^ (function as usize).wrapping_mul(NOTED_SLOT_MIX)) & (NOTED_SITE_CALLEES - 1)
}

/// The script target index a call link names, with or without `PLAIN_LINK`.
#[inline(always)]
pub(super) fn link_index(link: u16) -> usize {
    usize::from(link & !PLAIN_LINK)
}

/// Conservative lane-stack admission room for `count` registers: whole blocks, at
/// least one. Only the logical range is initialized and made live.
pub(super) const fn fill_room<const BLOCK: usize>(count: usize) -> usize {
    let room = count.next_multiple_of(BLOCK);
    if room < BLOCK { BLOCK } else { room }
}

/// The start of a plain activation whose entry reads at most its first `fill` registers before
/// writing: writes `WINDOW_FILL_BLOCK` (8) or `SCRIPT_FILL_BLOCK` (16) `undefined` values inline
/// within the admitted `SCRIPT_FILL_BLOCK` room, delegating larger fills out of line (`fill_window_large`).
///
/// # Safety
/// `registers` has writable storage for `fill_room::<SCRIPT_FILL_BLOCK>(count)` values (`>= fill`),
/// none of them live, and `fill` covers every register read before writing (`ResidualProgram::entry_fill`).
#[inline(always)]
pub(super) unsafe fn fill_admitted_window(registers: *mut Value, fill: usize) {
    const _: () = assert!(WINDOW_FILL_BLOCK * 2 == SCRIPT_FILL_BLOCK);
    if fill > SCRIPT_FILL_BLOCK {
        // SAFETY: the function's contract guarantees at least `fill` writable slots at `registers`.
        return unsafe { fill_window_large(registers, fill, Value::UNDEFINED) };
    }
    let undef = std::hint::black_box(Value::UNDEFINED);
    for index in 0..WINDOW_FILL_BLOCK {
        // SAFETY: the admitted room holds at least `SCRIPT_FILL_BLOCK` values.
        unsafe { registers.add(index).write_unaligned(undef) };
    }
    if fill > WINDOW_FILL_BLOCK {
        for index in WINDOW_FILL_BLOCK..SCRIPT_FILL_BLOCK {
            // SAFETY: `SCRIPT_FILL_BLOCK` fits within the admitted room.
            unsafe { registers.add(index).write_unaligned(undef) };
        }
    }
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

/// `entry_fill` where only the function is at hand: its bound where derived already, else every
/// register (a fill that covers all is always sound).
pub(super) fn entry_fill_known(function: &Function) -> u16 {
    match function.register_roots.entry_live_known() {
        Some(live)
            if !quench_runtime::compile::liveness::RegisterMasks::too_large_to_keep(function) =>
        {
            live.min(function.registers)
        }
        _ => function.registers,
    }
}

/// Switches the record at `ip` to `row` for the rest of its view's life, in the running lane's view
/// (`requicken_at` with the context's base). `cx` is the running lane's context and `ip` a record of its view.
#[inline(never)]
#[cold]
pub(super) fn requicken(cx: *mut LaneContext, ip: Ip, row: LaneRow) {
    // SAFETY: the running lane's context, whose base is the view's first record.
    unsafe { requicken_at((*cx).base, ip, row) };
}

/// Switches the record at `ip` to `row` for the rest of its view's life: a one-way step of
/// the record's state machine, taken when an execution of the record shows the row it has
/// does not fit the site. Every row a record may switch between computes the same result.
/// `base` is the first record of the view `ip` belongs to, which holds the record's kind.
/// Out of line and cold: a record takes it once, and inlined into a row its tests and calls had
/// given the row's hot path a stack frame.
///
/// # Safety
/// `base` is the first record of the view holding `ip`, and `ip` is a record of it.
#[inline(never)]
#[cold]
pub(super) unsafe fn requicken_at(base: Ip, ip: Ip, row: LaneRow) {
    // SAFETY: `ip` comes from `LaneView::records`, whose records live in `UnsafeCell`s; the
    // lane runs on the view's thread, and no reference to the record's handler is live. A
    // header record a loop site holds keeps `loop_header_miss`, and the site the row.
    unsafe {
        let current = record_row(base, ip);
        if current.kind() == lane_row!(loop_header_miss).kind() {
            let site = header_site_in_lane(ip);
            (*site).header_row.set(row);
            return;
        }
        if loop_kernel::requicken_kernel(base, ip, row) {
            return;
        }
        // A record whose result carries flags keeps its edge's general step (`derive_lane_view`).
        if current.kind() == lane_row!(general_step_in_lane).kind()
            && (*ip).a & !quench_runtime::bytecode::REGISTER_MASK != 0
        {
            return;
        }
        // A numeric local target's row (`FLAG_LOCAL_RESULT`) is the only row that reads such an `a`: any other
        // row the record would take is the general step.
        if is_local_result_row(current.kind()) && !is_local_result_row(row.kind()) {
            set_record_row(base, ip, lane_row!(general_step_in_lane));
            return;
        }
        set_record_row(base, ip, trusted_this_handler(row));
    }
}

/// The record index of `ip` in the running view: the PC its slow paths read the function's
/// instruction, sites and frames at. The one place a record's PC is computed (`record_pc`), so a
/// view whose records are not its function's one per PC (an inlining view, N7) maps them here.
///
/// # Safety
/// `cx` is the running lane's context and `ip` a record of its view.
#[inline(always)]
pub(crate) unsafe fn record_pc(cx: *const LaneContext, ip: Ip) -> usize {
    // SAFETY: the function's contract: the view's records start at the context's base.
    unsafe { pc_in_view((*cx).base, ip) }
}

/// The PC of the record at `ip` of the view whose records start at `base` (`record_pc` for a view
/// that is not the running one: an activation's caller, a region's).
///
/// # Safety
/// `ip` is a record of the view whose records start at `base`.
#[inline(always)]
pub(crate) unsafe fn pc_in_view(base: Ip, ip: Ip) -> usize {
    // A record of an inlined view (N7) is at its origin's PC, whichever records `base` starts.
    if inlined_views::may_be_inlined(ip)
        && let Some(pc) = inlined_views::original_pc(ip)
    {
        return pc;
    }
    // SAFETY: the function's contract.
    unsafe { ip.offset_from(base) as usize }
}

/// The row a record takes for `row`: its trusted form while the lane trusts `this`: every
/// activation's `this` is one a tier bound and checked once (`note_lane_this`, `CallFrame::call_this_bound`).
#[inline]
pub(super) fn trusted_this_handler(row: LaneRow) -> LaneRow {
    let Some(&(_, trusted)) = TRUSTED_THIS_ROWS
        .iter()
        .find(|(plain, _)| plain.kind() == row.kind())
    else {
        return row;
    };
    let cx = context_in_lane();
    if cx.is_null() {
        return row;
    }
    // SAFETY: the running lane's context.
    let vm = unsafe { vm(cx) };
    if vm.lane.this_trust.get() == THIS_TRUSTED {
        trusted
    } else {
        row
    }
}

/// The check once per activation of the `this` the lane binds for it (N4): a `this` that is no direct
/// object retires the trust for good, and every trusted row takes its checked form
/// (`retire_this_trust`). Every lane binding of an activation's `this` makes it.
/// `this_rows` is whether the activation's view has `this` sites (`LaneView::this_rows`), `true` where it is not known.
#[inline(always)]
pub(crate) fn note_lane_this(vm: &Vm, this: Value, this_rows: impl FnOnce() -> bool) {
    if this.direct_object_index().is_none()
        && vm.lane.this_trust.get() != THIS_RETIRED
        && this_rows()
    {
        retire_this_trust(vm);
    }
}

/// `note_lane_this` for the general loop's frame `frame` the lane resumes, its view found in the context's table.
#[inline]
pub(super) fn note_frame_this(cx: *mut LaneContext, vm: &Vm, frame: usize, this: Value) {
    note_lane_this(vm, this, || {
        let function = vm.frames[frame].function;
        // SAFETY: the context's table lives as long as its program entry.
        unsafe { (*cx).views.as_ref() }
            .and_then(|views| views.get(function as usize))
            .and_then(quench_runtime::vm::program_store::derived_lane_view)
            .is_none_or(|view| view.this_rows)
    });
}

/// Retires the lane's `this` trust (`note_lane_this`): every view's trusted rows take their checked forms.
/// A linked ahead image retires it too: its bodies run compiled under `--no-jit` and hand activations
/// back to the lane (`CompiledAheadLanesVm::load_ahead_images`).
#[cold]
#[inline(never)]
pub(crate) fn retire_this_trust(vm: &Vm) {
    vm.lane.this_trust.set(THIS_RETIRED);
    quench_runtime::tier_surface::retire_this_holders();
    vm.programs.rewrite_lane_rows(&|kind| {
        TRUSTED_THIS_ROWS
            .iter()
            .find(|(_, trusted)| trusted.kind() == kind)
            .map(|(plain, _)| *plain)
    });
}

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

/// The largest script call cache `policy` allows.
pub(super) fn script_call_targets(policy: quench_runtime::MemoryPolicy) -> usize {
    SCRIPT_CALL_TARGETS[policy as usize]
}

/// Drops the entries of `held` that activations from index `depth` on own. Activations push
/// their entries innermost last, so the owners ascend and those entries are a suffix: the
/// common case, none, is one comparison.
#[inline(always)]
pub(super) fn drop_owned_entries<T>(held: &mut Vec<(usize, T)>, depth: usize) {
    if held.last().is_some_and(|(owner, _)| *owner >= depth) {
        let first = held.partition_point(|(owner, _)| *owner < depth);
        held.truncate(first);
    }
}
