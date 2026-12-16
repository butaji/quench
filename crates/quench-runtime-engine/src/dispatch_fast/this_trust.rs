//! dispatch_fast: this trust.
pub(crate) use crate::compiled::lane_words::entry_fill;
use super::*;
use crate::dispatch_fast::rewrite;

/// Odd multiplier that spreads a callee's function index over the noted slots.
const NOTED_SLOT_MIX: usize = 0x9E37;

/// Whether a leaf of `form` runs with its receiver bound (`THIS_LEAF`, `CONTEXT_LEAF`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) const fn leaf_binds_this(form: LeafForm) -> bool {
    quench_runtime::staged::call_leaf::binds_this(form)
}

/// The `LaneStack::noted` entry of a link address and callee function.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn noted_slot(address: usize, function: u32) -> usize {
    ((address >> 1) ^ (function as usize).wrapping_mul(NOTED_SLOT_MIX)) & (NOTED_SITE_CALLEES - 1)
}

/// The script target index a call link names, with or without `PLAIN_LINK`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn link_index(link: u16) -> usize {
    usize::from(link & !PLAIN_LINK)
}

/// Conservative lane-stack admission room for `count` registers: whole blocks, at
/// least one. Only the logical range is initialized and made live.
pub(super) const fn fill_room<const BLOCK: usize>(count: usize) -> usize {
    let room = count.next_multiple_of(BLOCK);
    if room < BLOCK { BLOCK } else { room }
}

/// The start of a plain activation of `count` registers, whose admission reserved whole
/// `SCRIPT_FILL_BLOCK`s past them (`ScriptCallTarget::room`), every one of the first `fill`
/// `undefined`: a `fill` within one `WINDOW_FILL_BLOCK` takes that block's fixed stores, the
/// values past it landing in registers no instruction reads before writing or in the reserved
/// room, so it makes no test of its count; a longer one fills all `count`.
///
/// # Safety
/// `registers` has writable storage for `fill_room::<SCRIPT_FILL_BLOCK>(count)` values, none
/// of them live, and `fill` covers every register the activation's function reads before
/// writing (`ResidualProgram::entry_fill`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) unsafe fn fill_admitted_window(registers: *mut Value, fill: usize, count: usize) {
    const _: () = assert!(WINDOW_FILL_BLOCK <= SCRIPT_FILL_BLOCK);
    if fill > WINDOW_FILL_BLOCK {
        // SAFETY: the function's contract.
        return unsafe { fill_window(registers, count, Value::UNDEFINED) };
    }
    for index in 0..WINDOW_FILL_BLOCK {
        // SAFETY: the admitted room holds a whole block.
        unsafe { registers.add(index).write_unaligned(Value::UNDEFINED) };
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

/// The record index of `ip` in the running view: the PC its slow paths read the function's
/// instruction, sites and frames at. The one place a record's PC is computed (`record_pc`), so a
/// view whose records are not its function's one per PC (an inlining view, N7) maps them here.
///
/// # Safety
/// `cx` is the running lane's context and `ip` a record of its view.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn record_pc(cx: *const LaneContext, ip: Ip) -> usize {
    // SAFETY: the function's contract: the view's records start at the context's base.
    unsafe { pc_in_view((*cx).base, ip) }
}

/// The PC of the record at `ip` of the view whose records start at `base` (`record_pc` for a view
/// that is not the running one: an activation's caller, a region's).
///
/// # Safety
/// `ip` is a record of the view whose records start at `base`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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


/// The `this`-trusted pairs a switch takes (`TRUSTED_THIS_ROWS`) while the running lane trusts `this`:
/// every activation's `this` is one a tier bound and checked once (`note_lane_this`, `CallFrame::call_this_bound`).
/// None outside a lane or once the lane has retired the trust.
pub(super) fn trusted_rows() -> &'static [(LaneRow, LaneRow)] {
    let cx = context_in_lane();
    if cx.is_null() {
        return &[];
    }
    // SAFETY: the running lane's context.
    if unsafe { vm(cx) }.lane.this_trust.get() == THIS_TRUSTED {
        &TRUSTED_THIS_ROWS
    } else {
        &[]
    }
}

/// The check once per activation of the `this` the lane binds for it (N4): a `this` that is no direct
/// object retires the trust for good, and every trusted row takes its checked form
/// (`retire_this_trust`). Every lane binding of an activation's `this` makes it.
/// `this_rows` is whether the activation's view has `this` sites (`LaneView::this_rows`), `true` where it is not known.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[unsafe(export_name = "quench_lane_retire_this_trust")]
pub(crate) fn retire_this_trust(vm: &Vm) {
    vm.lane.this_trust.set(THIS_RETIRED);
    quench_runtime::tier_surface::retire_this_holders();
    rewrite::every_view(&vm.programs, &|kind| {
        TRUSTED_THIS_ROWS
            .iter()
            .find(|(_, trusted)| trusted.kind() == kind)
            .map(|(plain, _)| *plain)
    }, crate::dispatch_fast::rewrite::Why::RETIRE.rule());
}
const _: [fn(&quench_runtime::vm::Vm); 2] = [retire_this_trust, crate::compiled::lane_interface::retire_this_trust];



/// The largest script call cache `policy` allows.
pub(super) fn script_call_targets(policy: quench_runtime::MemoryPolicy) -> usize {
    SCRIPT_CALL_TARGETS[policy as usize]
}

/// Drops the entries of `held` that activations from index `depth` on own. Activations push
/// their entries innermost last, so the owners ascend and those entries are a suffix: the
/// common case, none, is one comparison.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn drop_owned_entries<T>(held: &mut Vec<(usize, T)>, depth: usize) {
    if held.last().is_some_and(|(owner, _)| *owner >= depth) {
        let first = held.partition_point(|(owner, _)| *owner < depth);
        held.truncate(first);
    }
}
