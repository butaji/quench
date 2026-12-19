//! dispatch_fast: body targets and rooms.
#![allow(unused_imports)]
use super::*;
use quench_runtime::staged::call::room_fits;
use quench_runtime::vm::engine_types::{FrameMap, Home, frame_lens};

/// The script targets the call record at `pc` of `view` linked (`call_link`), newest first:
/// its latest and its history (`LaneStack::call_sites`), each where a plain call of it binds
/// an ordinary `this` and activates in place: what a lane body inlines (`lane_unit::unit`).
#[unsafe(export_name = "quench_lane_site_targets_in_lane")]
pub(crate) fn site_targets_in_lane(
    vm: &Vm,
    view: &LaneView,
    pc: u32,
) -> Vec<crate::compiled::CallTarget> {
    // SAFETY: the view holds a record per PC; reading its link changes nothing.
    let Some(record) = view
        .records
        .get(pc as usize)
        .map(|record| unsafe { &*record.get() })
    else {
        return Vec::new();
    };
    let history = vm.lane_stack.call_sites.borrow();
    // The callees the site resolved or memoized, in the order first seen (`LaneStack::note_site_callee`).
    let recorded = history
        .get(&std::ptr::from_ref(&record.call_link).addr())
        .map(|recorded| recorded.as_slice());
    match linked_site_target(vm, &record.call_link, recorded) {
        Some(latest) => latest_first_targets(latest, recorded),
        None => match recorded {
            Some(recorded) => recorded.iter().rev().copied().collect(),
            None => inlined_site_targets(view, pc),
        },
    }
}
const _: [fn(&quench_runtime::vm::Vm, &quench_runtime::vm::engine_types::LaneView, u32) -> Vec<crate::compiled::CallTarget>; 2] = [site_targets_in_lane, crate::compiled::lane_interface::site_targets_in_lane];

/// Whether `site_targets_in_lane` would name a callee at `pc` of `view`: the same answer, without building the list.
#[unsafe(export_name = "quench_lane_site_has_targets_in_lane")]
pub(crate) fn site_has_targets_in_lane(vm: &Vm, view: &LaneView, pc: u32) -> bool {
    // SAFETY: as `site_targets_in_lane`; reading the record's link changes nothing.
    let Some(record) = view
        .records
        .get(pc as usize)
        .map(|record| unsafe { &*record.get() })
    else {
        return false;
    };
    let history = vm.lane_stack.call_sites.borrow();
    let recorded = history
        .get(&std::ptr::from_ref(&record.call_link).addr())
        .map(|recorded| recorded.as_slice());
    linked_site_target(vm, &record.call_link, recorded).is_some()
        || match recorded {
            Some(recorded) => !recorded.is_empty(),
            None => view.body_view_in_lane().is_some_and(|method| {
                method
                    .inlined
                    .iter()
                    .any(|frame| is_inlined_call_at(frame, pc))
            }),
        }
}
const _: [fn(&quench_runtime::vm::Vm, &quench_runtime::vm::engine_types::LaneView, u32) -> bool; 2] = [
    site_has_targets_in_lane,
    crate::compiled::lane_interface::site_has_targets_in_lane,
];

/// The entry of the callee the call record linked at `link` names now, where it is still a plain
/// target of the active program that `recorded` admits (`site_targets_in_lane`).
fn linked_site_target<'a>(
    vm: &'a Vm,
    link: &std::cell::Cell<u16>,
    recorded: Option<&[crate::compiled::CallTarget]>,
) -> Option<&'a ScriptCallTarget> {
    // A collection since the site linked retires its entry; the callee's own entry of this
    // generation, where a call resolved it again, is the same target. A linked entry another
    // site's callee took since names no callee of this site.
    vm.lane_stack
        .resolved
        .script_targets
        .entries
        .get(link_index(link.get()))
        .and_then(|linked| {
            if linked.admission.of_generation(vm.lane_stack.admission) {
                Some(linked)
            } else {
                // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target.
                vm.script_call_entry(linked.callee)
                    .map(|target| unsafe { &*target })
            }
        })
        .filter(|target| {
            target.program() == vm.active.program
                && target.entry.activates_registers_only()
                && target.this_binding.binds_receiver()
                && recorded.is_none_or(|recorded| {
                    recorded
                        .iter()
                        .any(|site| site.identity() == Some(target.callee))
                })
        })
}

/// `latest`, the site's current callee, then the callees `recorded` holds newest first, at most
/// `POLYMORPHISM` of them (`site_targets_in_lane`).
fn latest_first_targets(
    latest: &ScriptCallTarget,
    recorded: Option<&[crate::compiled::CallTarget]>,
) -> Vec<crate::compiled::CallTarget> {
    let latest = crate::compiled::CallTarget {
        callee: crate::compiled::CalleeBinding::Identity(latest.callee),
        function: latest.function,
    };
    std::iter::once(latest)
        .chain(
            recorded
                .into_iter()
                .flatten()
                .rev()
                .copied()
                .filter(|target| *target != latest),
        )
        .take(crate::compiled::tier_policy::POLYMORPHISM)
        .collect()
}

// A site that runs only in its function's lane body, or that a read memo answers,
// links nothing current: the callees it recorded, else the body's own inlined calls
// (`lane_unit::InlinedCall`), are its targets.
fn inlined_site_targets(view: &LaneView, pc: u32) -> Vec<crate::compiled::CallTarget> {
    view.body_view_in_lane().map_or_else(Vec::new, |method| {
        method
            .inlined
            .iter()
            .filter(|frame| is_inlined_call_at(frame, pc))
            .map(|frame| frame.target)
            .collect()
    })
}

/// Whether `frame` is an inlined call of the caller's own body made at `pc`.
fn is_inlined_call_at(frame: &quench_runtime::vm::engine_types::InlinedCall, pc: u32) -> bool {
    frame.parent.is_none() && frame.call == pc
}

/// `site_targets_in_lane` of any function of the running program, by its view.
pub(super) fn unit_targets_in_lane(
    cx: *mut LaneContext,
    function: u32,
    pc: u32,
) -> Vec<crate::compiled::CallTarget> {
    // SAFETY: the program's views outlive the lane run.
    let Some(view) = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return Vec::new();
    };
    site_targets_in_lane(unsafe { vm(cx) }, view, pc)
}

/// Records the forwarded initializer the construction at `i` ran, which a body may call by
/// its entry (`construct_callee_in_lane`).
pub(super) fn note_construct_site(
    vm: &Vm,
    i: &LaneInstruction,
    constructor: Value,
    forwarded: &ScriptCallTarget,
) {
    if vm.execution.compiles() {
        vm.lane_stack.note_site_callee(
            &i.call_link,
            crate::compiled::CallTarget {
                callee: crate::compiled::CalleeBinding::Forwarded {
                    through: constructor,
                    callee: forwarded.callee,
                },
                function: forwarded.function,
            },
        );
    }
}

/// Whether a lane body's run may call bodies by their compiled entries: the lane may make
/// their activations should it leave inside one (`body_call_helper`'s own conditions).
pub(crate) fn direct_calls_in_lane(cx: *mut LaneContext) -> crate::compiled::region_lend::CalleeEntries {
    use crate::compiled::region_lend::CalleeEntries;
    let vm = unsafe { vm(cx) };
    let hosts_script_calls = vm.lane_stack.hosts_script_calls_allowed();
    // A direct callee's registers follow the caller's window, where an activation that keeps its
    // locals there (`context_locals_in_window_in_lane`) has them: such a run calls through the lane.
    let direct = hosts_script_calls
        && vm.call.construct_target.is_none()
        && !unsafe { context_locals_in_window_in_lane(cx as usize) };
    if direct { CalleeEntries::Direct } else { CalleeEntries::Lane }
}

/// Whether a run of `own`'s specialized body may start: the one thing per run it cannot
/// prove at specialization, that the lane can make the activation of a call it inlines
/// should it leave inside one (`body_inlined_activation_in_lane`). `pending` activations are
/// the running body's own, which its call has not pushed yet (`enter_cell_body_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn body_admits_in_lane(
    cx: *mut LaneContext,
    method: &crate::compiled::LaneMethod,
    pending: usize,
) -> bool {
    room_admits_in_lane(cx, method.recovery_space(), pending)
}

/// Whether the lane has the room `room` names: the activations and values a leave inside an inlined
/// callee of native code about to run makes (`body_inlined_activation_in_lane`), past the `pending`
/// activations the running body's own call has not pushed.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn room_admits_in_lane(
    cx: *mut LaneContext,
    room: LaneRecoverySpace,
    pending: usize,
) -> bool {
    // The values past the stack's top hold the frame slots the rows write past a lane activation's
    // registers (`LaneRecoverySpace::reaching`), whether or not the code inlines an activation.
    room_fits(
        &mut read_stage(cx),
        lane_room_in_lane(cx, room, pending),
    )
}

/// A compiled region's recovery demand may exceed the calls the lane has observed: the lane grows
/// in place for it (`room_prepare_in_lane`), and whether it did. A caller that grew re-reads its
/// registers from the context and goes on in the lane.
#[cold]
#[inline(never)]
pub(super) fn body_prepare_recovery_in_lane(
    cx: *mut LaneContext,
    method: &crate::compiled::LaneMethod,
) -> bool {
    room_prepare_in_lane(cx, method.recovery_space())
}

/// Grows the lane stacks in place to the room `room` names (`room_admits_in_lane`), whether it grew
/// them. The lane's registers move with the values (`LaneStack::rebase_after_grow`), so the lane goes
/// on where it was: a caller re-reads its registers from the context after a grow.
#[cold]
#[inline(never)]
pub(super) fn room_prepare_in_lane(cx: *mut LaneContext, room: LaneRecoverySpace) -> bool {
    let vm = unsafe { vm(cx) };
    let values = vm.lane_stack.values.room() < room.values;
    let activations =
        vm.lane_stack.frame_capacity() - vm.lane_stack.activation_count() < room.activations;
    if !values && !activations {
        return false;
    }
    if values {
        vm.lane_stack.reserve_values(cx, room.values);
    }
    if activations {
        vm.lane_stack.records_mut().reserve(room.activations);
    }
    vm.lane_stack.refresh_activation_limit();
    true
}

/// The activation native code that left inside inlined `frame` of `run`, at its callee's
/// PC `pc`, continues in: the activations the calls of the frame and the frames around it
/// make (`push_activation_in_lane`), outermost first, each holding the registers native code
/// held for it (`Vm::scratch_in_lane`); the innermost's record at `pc`. Each frame's call
/// guard proved its callee the inlined one, whose resolution is a function of it; a cache
/// that dropped its entry resolves it again.
pub(super) fn body_inlined_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    base: Ip,
    run: InlinedRun<'_>,
    frame: usize,
    pc: u32,
) -> (Registers, Ip, Carried) {
    let frames = run.frames;
    if run.framed {
        // Only the frames' own reach: the scratch window may be wider (another code's), past this storage.
        // SAFETY: the run's registers hold the activation the inlined frames adopt (`LaneRecoverySpace`).
        unsafe {
            Vm::adopt_window_in_lane(
                r.0.cast_const(),
                usize::from(run.caller_registers),
                crate::compiled::window_width(frames, run.caller_registers),
            );
        }
    }
    let (registers, records, view) = enter_inlined_chain(cx, &run, frame, (r, base), pc);
    // SAFETY: the innermost activation's view holds a record for each of its function's PCs.
    let resume = unsafe { records.add(pc as usize) };
    (
        registers,
        resume,
        carried_at_in_lane(cx, view, registers, pc),
    )
}

/// Enters the chain of inlined frames from the outermost frame of `frame`'s chain down to `frame`,
/// each from the registers and records of the frame it is inlined into (`enter_inlined_frame`),
/// starting at `(registers, records)`; the innermost's registers, records and view are returned.
fn enter_inlined_chain(
    cx: *mut LaneContext,
    run: &InlinedRun<'_>,
    frame: usize,
    (registers, records): (Registers, Ip),
    pc: u32,
) -> (Registers, Ip, *const LaneView) {
    let frames = run.frames;
    let mut chain = vec![frame];
    while let Some(parent) = frames[*chain.last().expect("a chain has a frame")].parent {
        chain.push(parent);
    }
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let mut state = (registers, records, std::ptr::null::<LaneView>());
    for (depth, &index) in chain.iter().enumerate().rev() {
        state = enter_inlined_frame(
            cx,
            code,
            run,
            &chain,
            (depth, index),
            (state.0, state.1),
            pc,
        );
    }
    state
}

/// Enters the frame `index` of `chain` (at `depth`) from the registers and records of the frame it
/// is inlined into: its callee is pushed, and the registers, records and view it runs with are
/// returned (`body_inlined_activation_in_lane`).
fn enter_inlined_frame(
    cx: *mut LaneContext,
    code: &ResidualProgram,
    run: &InlinedRun<'_>,
    chain: &[usize],
    (depth, index): (usize, usize),
    (registers, records): (Registers, Ip),
    pc: u32,
) -> (Registers, Ip, *const LaneView) {
    let frames = run.frames;
    let call = frames[index];
    let vm = unsafe { vm(cx) };
    // Cache eviction is not invalidation of an immutable callee binding: a lifecycle
    // edge retires the body first (`ProgramStore::retire_dead_native_calls`). Resolve
    // only when recovery needs the activation, rather than scanning at entry.
    // A frame bound by its function (closed world) names no closure: its callee register holds it,
    // live through the frame.
    let parent = call.parent_base(frames);
    let callee = call
        .target
        .identity()
        .unwrap_or_else(|| registers.get(rebased(call.callee_register, parent)));
    let target = resolve_inlined_target(vm, code, callee, index, parent, call, frames);
    // SAFETY: the record is the call's in its parent's view.
    let record = unsafe { records.add(call.call as usize) };
    let callee = push_inlined_callee(cx, vm, registers, record, &target, call, parent);
    // The frame's registers live where it stands, the leave's PC or its inner frame's
    // call; the exit wrote only those, the rest keep the activation's.
    let at = match depth.checked_sub(1) {
        Some(inner) => frames[chain[inner]].call,
        None => pc,
    };
    restore_frame_registers(code, call, at, run.caller_registers, callee);
    // The activation's records start at the context's base, past any tier prologue its
    // entry record is.
    (callee, unsafe { (*cx).base }, target.view)
}

/// Pushes the activation of the resolved `target` of inlined `call`, its `record` in the parent's
/// view and its window in `registers` (the frame's parent `parent` past it), and returns the
/// callee's registers (`enter_inlined_frame`).
fn push_inlined_callee(
    cx: *mut LaneContext,
    vm: &mut Vm,
    registers: Registers,
    record: Ip,
    target: &ScriptCallTarget,
    call: crate::compiled::InlinedCall,
    parent: Register,
) -> Registers {
    let raw_receiver = if call.receiver.raw() == u16::MAX {
        // SAFETY: `registers` is the active frame's window.
        unsafe { this_in_lane(cx, registers) }.unwrap_or(Value::UNDEFINED)
    } else if call.receiver.raw() == u16::MAX - 1 {
        Value::UNDEFINED
    } else {
        registers.get(rebased(call.receiver, parent))
    };
    let this = call_this_in_lane(vm, target, raw_receiver)
        .expect("a direct-object receiver binds itself");
    // The frame's own window and count: a call through `call` passes past its receiver
    // (`lane_unit::InlinedCall::function_call`). Zero-arg calls may use a dummy window.
    // SAFETY: when `call.arguments > 0`, the call's window of `registers` holds its values.
    let passed = if call.arguments == 0 {
        registers.0.cast_const()
    } else {
        unsafe {
            registers
                .0
                .add(rebased(call.window, parent).index())
                .cast_const()
        }
    };
    let (callee, _) = LanePlainEntry::<false, false>::new(cx, (registers, record), target, passed, (this, false))
        .enter(call.arguments);
    callee
}

/// The cache row of the callee `callee` of frame `index`, resolved when the cache has none
/// (`body_inlined_activation_in_lane`).
fn resolve_inlined_target(
    vm: &mut Vm,
    code: &ResidualProgram,
    callee: Value,
    index: usize,
    parent: Register,
    call: crate::compiled::InlinedCall,
    frames: &[crate::compiled::InlinedCall],
) -> ScriptCallTarget {
    vm.script_call_entry(callee)
        // SAFETY: copy the current cache row before any cache mutation.
        .map(|target| unsafe { *target })
        .or_else(|| vm.resolve_call_target_in_lane(code, callee, true))
        .unwrap_or_else(|| panic!("an inlined callee resolves: {:#x} (frame {index} of {}, callee register {:?}, parent {parent:?}, function {}, call {})",
            callee.to_bits(), frames.len(), call.callee_register, call.target.function, call.call))
}

/// Writes the values of frame `call`'s own window into `callee`'s registers, keeping the ones the
/// frame's live registers at `at` do not hold (`frame_lens::put`).
fn restore_frame_registers(
    code: &ResidualProgram,
    call: crate::compiled::InlinedCall,
    at: u32,
    caller_registers: u16,
    callee: Registers,
) {
    let map = inlined_frame_map(code, call, at, caller_registers);
    let start = call.base.raw() - caller_registers;
    let mut window = Vec::with_capacity(usize::from(call.registers));
    Vm::scratch_in_lane(usize::from(start), usize::from(call.registers), |_, value| {
        window.push(value);
    });
    // SAFETY: the callee's register file holds `call.registers` registers from its register 0, and
    // no reference into it is live.
    let registers = unsafe {
        std::slice::from_raw_parts_mut(callee.0, usize::from(call.registers))
    };
    frame_lens::put(
        &map,
        |home| match home {
            Home::Scratch(slot) => window.get(usize::from(slot - start)).copied(),
        },
        registers,
    );
}

/// The registers of frame `call` live at `at`, each with its home in the entry's scratch window: the
/// callee's register `r` is scratch slot `call.base - caller_registers + r` (`restore_frame_registers`).
fn inlined_frame_map(
    code: &ResidualProgram,
    call: crate::compiled::InlinedCall,
    at: u32,
    caller_registers: u16,
) -> FrameMap {
    let live = code.register_root_masks(call.target.function);
    let start = call.base.raw() - caller_registers;
    let live = (0..call.registers)
        .filter(|&register| live.is_none_or(|live| live.is_live(at as usize, Register::from_raw(register))))
        .map(|register| (Register::from_raw(register), Home::Scratch(start + register)))
        .collect();
    FrameMap { live }
}

/// What an activation carries into the record at `pc` of its function's `view`: the script
/// state, and the accumulator where the record reads one.
/// The register `register` of a window whose first register is `base` (a callee's register of its parent's file).
pub(super) fn rebased(register: Register, base: Register) -> Register {
    Register::from_raw(register.raw() - base.raw())
}

pub(super) fn carried_at_in_lane(
    cx: *mut LaneContext,
    view: *const LaneView,
    registers: Registers,
    pc: u32,
) -> Carried {
    let mut carried = Carried::script(cx);
    // SAFETY: a resolved target's view outlives the lane run.
    if let Some(&register) = unsafe { &*view }.accumulator_registers.get(pc as usize)
        && register != NO_ACCUMULATOR
    {
        carried.acc = Slot::of(registers.get(Register::from_raw(register)));
    }
    carried
}
