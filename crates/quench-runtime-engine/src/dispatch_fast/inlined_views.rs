//! The inlined views of the lane (N7): a function's second record array, derived from its inlining
//! unit (`compiled::lane_unit::unit`), whose records run the callees its call sites link in place.
//! The function's own view stays: it owns every per-PC table, and a run in the inlined view leaves
//! to it at any caller origin (`record_pc`). This registry maps an inlined record to its origin by
//! the record's address, so a slow path's PC is the original's whichever view the run is in.


/// Where a call's passed-argument count and receiver sit in its record's `imm` word (`mark_call`).
const FILL_SHIFT: u32 = 8;
const RECEIVER_SHIFT: u32 = 16;
use super::*;
use crate::compiled::lane_unit::{InlinedCall, Origin};
use quench_runtime::vm::engine_types::{Ip, LaneView};

#[path = "inlined_views/construction.rs"]
mod construction;
use construction::install;
pub(crate) use construction::make_inlined_view;

#[path = "inlined_views/registry.rs"]
mod registry;
pub(crate) use registry::{InlinedView, inlined_of, may_be_inlined, original_pc};
use registry::{register, with_inlined};

/// Where the run continues once it leaves the inlined record at `ip` with registers `r`: at a caller
/// origin, the same PC of the function's own records; inside an inlined frame, the frames its
/// calls make (`body_inlined_activation_in_lane`), at the callee's own record.
pub(crate) fn leave(
    cx: *mut super::LaneContext,
    r: super::Registers,
    ip: Ip,
) -> (super::Registers, Ip, super::Carried) {
    let (pc, frames, chain, original) = left_at(ip);
    // SAFETY: the function's own view outlives the run.
    let (mut records, mut view, mut registers) = (unsafe { (*original).records() }, original, r);
    // SAFETY: the running lane's context.
    unsafe { (*cx).base = records };
    // The activations of the inlined frames around `pc`, outermost first, each entered as its
    // call's (`step_entry_of`) and holding its registers as the unit's window `r` holds them.
    for index in chain.into_iter().rev() {
        let call = &frames[index];
        let (target, at, passed, this) = inlined_binding(cx, &frames, index, registers, records);
        (registers, _) = LanePlainEntry::<false, false>::new(cx, at, &target, passed, this).enter(call.arguments);
        copy_inlined_values(registers, r, call);
        // SAFETY: the running lane's context, whose base the push made the callee's records.
        (records, view) = (unsafe { (*cx).base }, target.view);
    }
    // SAFETY: the innermost activation's view holds a record for each of its function's PCs.
    (
        registers,
        unsafe { records.add(pc as usize) },
        super::carried_at_in_lane(cx, view, registers, pc),
    )
}

/// The inlined record at `ip`'s origin: its PC in the innermost function, its view's frames, the
/// frames around the record, innermost first (none at a caller origin), and the function's own view.
fn left_at(ip: Ip) -> (u32, Box<[InlinedCall]>, Vec<usize>, *const LaneView) {
    let (origin, original, frames) = with_inlined(ip, |view, index| {
        (view.origins[index], view.original, view.frames.clone())
    })
    .expect("a leave is of an inlined record");
    let (pc, mut chain) = match origin {
        Origin::Caller(pc) => (pc, Vec::new()),
        Origin::Inlined { frame, pc } => (pc, vec![frame]),
    };
    while let Some(parent) = chain.last().and_then(|&frame| frames[frame].parent) {
        chain.push(parent);
    }
    (pc, frames, chain, original)
}

/// The callee target, the record and window the activation runs in, the passed-argument pointer and its `this`.
type InlinedBinding = (
    ScriptCallTarget,
    (super::Registers, Ip),
    *const Value,
    (Value, bool),
);

/// The callee's `this` of an inlined call: its receiver read from the parent's window, bound to the callee's target.
fn inlined_this(
    vm: &Vm,
    target: &ScriptCallTarget,
    registers: super::Registers,
    receiver: Register,
    parent: Register,
) -> Value {
    super::call_this_in_lane(vm, target, registers.get(super::body_targets_and_rooms::rebased(receiver, parent)))
        .expect("a direct-object receiver binds itself")
}

/// The activation the inlined call `frames[index]` makes from the parent's `records` and the window
/// `registers` holds: its callee's target, the call's place, the values it passes and its `this`.
fn inlined_binding(
    cx: *mut super::LaneContext,
    frames: &[InlinedCall],
    index: usize,
    registers: super::Registers,
    records: Ip,
) -> InlinedBinding {
    let call = frames[index];
    let vm = unsafe { super::vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let target = inlined_callee_target(vm, unsafe { &*(*cx).code }, &call);
    let parent = call.parent_base(frames);
    let this = inlined_this(vm, &target, registers, call.receiver, parent);
    // SAFETY: the record is the call's in its parent's records; the call's window of `registers`
    // holds its values.
    unsafe {
        let passed = registers
            .0
            .add(super::body_targets_and_rooms::rebased(call.window, parent).index())
            .cast_const();
        (
            target,
            (registers, records.add(call.call as usize)),
            passed,
            (this, false),
        )
    }
}

/// Copies the values the inlined `call` passes from the unit's window `caller` into its callee's
/// registers `callee`, the call's own registers past its base.
fn copy_inlined_values(callee: super::Registers, caller: super::Registers, call: &InlinedCall) {
    for register in 0..call.registers {
        callee.set(Register::from_raw(register), caller.get(call.base.offset(register)));
    }
}

/// The cached call target of an inlined call's callee, copied out of the cache where the cache holds it.
fn inlined_callee_target(
    vm: &mut Vm,
    code: &quench_runtime::ResidualProgram,
    call: &InlinedCall,
) -> ScriptCallTarget {
    let callee = call
        .target
        .identity()
        .expect("an inlined callee has its identity");
    // SAFETY: copy the cache row before anything changes the cache.
    vm.script_call_entry(callee)
        .map(|target| unsafe { *target })
        .or_else(|| vm.resolve_script_call_target(code, callee))
        .expect("an inlined callee resolves")
}

/// The record the general path runs for a lane exit at `ip`, a record of an inlined view: the
/// function's own, once the run leaves the view (`leave`).
#[cold]
#[inline(never)]
pub(crate) fn leave_at_exit(cx: *mut super::LaneContext, ip: Ip) -> Ip {
    // The span holds other records too.
    if with_inlined(ip, |_, _| ()).is_none() {
        return ip;
    }
    // SAFETY: the running lane's context; its registers are the inlined activation's.
    let r = unsafe { (*cx).registers };
    leave(cx, r, ip).1
}

/// Whether a tier claimed the view's function (`LaneView::claim_for_tier`): its prologue holds a
/// handler, which calls of the view enter first. An installed inlined view replaces the view as
/// a call's target, which would skip that prologue.
pub(crate) fn prologue_claimed(view: &LaneView) -> bool {
    // SAFETY: the lane runs on the view's thread; nothing writes the prologue during a call.
    !unsafe { (*view.prologue.get()).handler() }.is_null()
}

/// Makes and installs the inlined view of the function running the leaf call at `ip`, once the
/// call's link is proved (`script_call_leaf_prove_miss`), with every site linked so far, once per
/// function. Only for a function no tier claimed (`prologue_claimed`), and only from the
/// function's own records.
#[cold]
pub(crate) fn note_leaf_site(cx: *mut super::LaneContext, ip: Ip) {
    // SAFETY: the running lane's context.
    if may_be_inlined(ip) || !unsafe { (*cx).leaf.call }.is_null() {
        return;
    }
    let function = super::running_function_in_lane(cx);
    // SAFETY: the program's views outlive the lane run.
    let Some(original) = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return;
    };
    if prologue_claimed(original) {
        return;
    }
    let start = original.records().addr();
    let end = start
        + original.records.len() * size_of::<quench_runtime::vm::engine_types::LaneInstruction>();
    if !(start..end).contains(&ip.addr()) || original.entry.facts.get() == 0 {
        return;
    }
    let original: *const LaneView = original;
    // A function keeps one inlined view: the program arena holds every view it stores for the
    // program's life, so a view made anew per proved site would hold each earlier one too.
    if inlined_of(original).is_some() {
        return;
    }
    let Some((view, registers)) = make_inlined_view(cx, function, original) else {
        return;
    };
    install(cx, function, original, view, registers);
}

/// The inlined frame the marker's call makes, its record's next one carried; `None` where `leave_inlined` takes the call.
fn inlined_call_step(r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Option<Resumed> {
    use quench_runtime::staged::inlined_call::{InlinedCallWords, InlinedFrame, step_inlined_call_of};
    let count = |shift: u32| u16::from((i.imm() >> shift) as u8);
    let words = InlinedCallWords {
        callee: r.get(Register::from_raw(i.a)).to_bits(),
        receiver: r.get(Register::from_raw((i.imm() >> RECEIVER_SHIFT) as u16)).to_bits(),
        arguments: r.0.wrapping_add(usize::from(i.b)) as u64,
        window: r.0.wrapping_add(usize::from(i.c)) as u64,
    };
    let frame = InlinedFrame { identity: i.mode, passed: count(0), fill: count(FILL_SHIFT) };
    if step_inlined_call_of(&mut quench_runtime::staged::Concrete::new(), words, frame, ()).is_none() {
        return None;
    }
    Some(Resumed::At(r, following(ip), view))
}

miss_projection! { @raw
    /// The call marker of an inlined frame (`mark_call`): where the callee register holds the frame's
    /// callee and the receiver binds itself (a direct object), the values passed move to the callee's
    /// first registers, its other registers live at entry start `undefined`, and the callee's records
    /// run next.
    /// Any other call leaves at the call (`leave_inlined`), before any of its effects.
    pub(crate) fn inlined_call_marker<>(cx, r, ip, i, view)
        chain [ let Some(resumed) = inlined_call_step(r, ip, i, view), else sibling!(leave_inlined as Handler); resume resumed ]
}
/// The record the function's own records continue at, leaving the inlined one at `ip`.
fn leave_step(cx: *mut LaneContext, r: Registers, ip: Ip) -> Resumed {
    let (r, ip, carried) = leave(cx, r, ip);
    Resumed::At(r, ip, carried)
}

miss_projection! {
    /// Leaves the inlined record at `ip` for the function's own records (`leave`): a marker whose call
    /// is another, and any miss of an inlined callee's record.
    #[cold]
    #[inline(never)]
    pub(crate) fn leave_inlined<>(cx, r, ip, i, view)
        chain [ resume leave_step(cx, r, ip) ]
}