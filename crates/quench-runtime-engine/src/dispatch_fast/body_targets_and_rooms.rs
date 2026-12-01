//! dispatch_fast: body targets and rooms.
#![allow(unused_imports)]
use super::*;

/// The script targets the call record at `pc` of `view` linked (`call_link`), newest first:
/// its latest and its history (`LaneStack::call_sites`), each where a plain call of it binds
/// an ordinary `this` and activates in place: what a lane body inlines (`lane_unit::unit`).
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
    let recorded = history.get(&std::ptr::from_ref(&record.call_link).addr());
    // A collection since the site linked retires its entry; the callee's own entry of this
    // generation, where a call resolved it again, is the same target. A linked entry another
    // site's callee took since names no callee of this site.
    let latest = vm
        .lane_stack
        .script_targets
        .entries
        .get(link_index(record.call_link.get()))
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
            target.program() == vm.active_program
                && target.entry.activates_registers_only()
                && target.this_binding.binds_receiver()
                && recorded.is_none_or(|recorded| {
                    recorded
                        .iter()
                        .any(|site| site.identity() == Some(target.callee))
                })
        });
    match latest {
        Some(latest) => {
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
        None => match recorded {
            Some(recorded) => recorded.iter().rev().copied().collect(),
            None => inlined_site_targets(view, pc),
        },
    }
}

// A site that runs only in its function's lane body, or that a read memo answers,
// links nothing current: the callees it recorded, else the body's own inlined calls
// (`lane_unit::InlinedCall`), are its targets.
fn inlined_site_targets(view: &LaneView, pc: u32) -> Vec<crate::compiled::CallTarget> {
    view.body_view_in_lane().map_or_else(Vec::new, |method| {
        method
            .inlined
            .iter()
            .filter(|frame| frame.parent.is_none() && frame.call == pc)
            .map(|frame| frame.target)
            .collect()
    })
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

/// The mean trips of the loop at `header` of any function of the running program per native
/// run of it (`LoopTier::mean_trip`): what its call sites are weighed by (`lane_unit::with_trips`).
pub(super) fn unit_trips_in_lane(cx: *mut LaneContext, function: u32, header: u32) -> Option<u64> {
    // SAFETY: the program's views outlive the lane run.
    let view = unsafe { &*(*cx).views }
        .get(function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)?;
    for site in &view.loops {
        if site.header == header {
            return site.tier.borrow().mean_trip();
        }
    }
    None
}

/// The dense capture slots of `callee`'s environment (`Vm::callee_capture_slots`).
pub(super) fn callee_captures_in_lane(cx: *mut LaneContext, callee: Value) -> (usize, usize) {
    unsafe { vm(cx) }.callee_capture_slots(callee)
}

/// Records the forwarded initializer the construction at `i` ran, which a body may call by
/// its entry (`construct_callee_in_lane`).
pub(super) fn note_construct_site(
    vm: &Vm,
    i: &LaneInstruction,
    constructor: Value,
    forwarded: &ScriptCallTarget,
) {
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

/// Whether a lane body's run may call bodies by their compiled entries: the lane may make
/// their activations should it leave inside one (`body_call_helper`'s own conditions).
pub(crate) fn direct_calls_in_lane(cx: *mut LaneContext) -> bool {
    let vm = unsafe { vm(cx) };
    let script_calls = unsafe { (*cx).script_calls };
    // A direct callee's registers follow the caller's window, where an activation that keeps its
    // locals there (`context_locals_in_window_in_lane`) has them: such a run calls through the lane.
    script_calls
        && !vm.with_scope_entered
        && vm.construct_target.is_none()
        && !unsafe { context_locals_in_window_in_lane(cx as usize) }
}

/// Whether a run of `own`'s specialized body may start: the one thing per run it cannot
/// prove at specialization, that the lane can make the activation of a call it inlines
/// should it leave inside one (`body_inlined_activation_in_lane`). `pending` activations are
/// the running body's own, which its call has not pushed yet (`enter_cell_body_in_lane`).
#[inline(always)]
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
#[inline(always)]
pub(super) fn room_admits_in_lane(
    cx: *mut LaneContext,
    room: LaneRecoverySpace,
    pending: usize,
) -> bool {
    let vm = unsafe { vm(cx) };
    // The values past the stack's top hold the frame slots the rows write past a lane activation's
    // registers (`LaneRecoverySpace::reaching`), whether or not the code inlines an activation.
    (room.activations == 0
        && (!vm.lane_stack.has_frames() || vm.lane_stack.values.room() >= room.values))
        || (vm
            .lane_stack
            .activation_limit
            .get()
            .saturating_sub(vm.lane_stack.activation_count() + pending)
            >= room.activations
            && vm.lane_stack.values.room() >= room.values
            && unsafe { (*cx).script_calls }
            && !vm.with_scope_entered)
}

/// A compiled region's recovery demand may exceed the calls the lane has observed.
/// Materialize before growing either Vec: live lane windows borrow their storage.
/// The caller must exit immediately and resume from its original semantic record.
#[cold]
#[inline(never)]
pub(super) fn body_prepare_recovery_in_lane(
    cx: *mut LaneContext,
    method: &crate::compiled::LaneMethod,
) -> bool {
    room_prepare_in_lane(cx, method.recovery_space())
}

/// Grows the lane stacks to the room `room` names (`room_admits_in_lane`), materializing the lane's
/// activations first; whether it grew them. The caller must exit at once and resume from its
/// original semantic record.
#[cold]
#[inline(never)]
pub(super) fn room_prepare_in_lane(cx: *mut LaneContext, room: LaneRecoverySpace) -> bool {
    let vm = unsafe { vm(cx) };
    if !unsafe { (*cx).script_calls } || vm.with_scope_entered {
        return false;
    }
    let values = vm.lane_stack.values.room() < room.values;
    let activations =
        vm.lane_stack.frame_capacity() - vm.lane_stack.activation_count() < room.activations;
    if !values && !activations {
        return false;
    }
    vm.materialize_lane_activations(cx);
    if values {
        vm.lane_stack.reserve_values(room.values);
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
        Vm::adopt_window_in_lane(
            r.0.cast_const(),
            usize::from(run.caller_registers),
            crate::compiled::window_width(frames, run.caller_registers),
        );
    }
    let mut chain = vec![frame];
    while let Some(parent) = frames[*chain.last().expect("a chain has a frame")].parent {
        chain.push(parent);
    }
    let (mut registers, mut records) = (r, base);
    let mut view = std::ptr::null::<LaneView>();
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    for (depth, &index) in chain.iter().enumerate().rev() {
        (registers, records, view) = enter_inlined_frame(
            cx,
            code,
            &run,
            &chain,
            (depth, index),
            (registers, records),
            pc,
        );
    }
    // SAFETY: the innermost activation's view holds a record for each of its function's PCs.
    let resume = unsafe { records.add(pc as usize) };
    (
        registers,
        resume,
        carried_at_in_lane(cx, view, registers, pc),
    )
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
    // live through the frame (`lane_region`'s liveness).
    let parent = call.parent_base(frames);
    let callee = call
        .target
        .identity()
        .unwrap_or_else(|| registers.get(call.callee_register - parent));
    let target = resolve_inlined_target(vm, code, callee, index, parent, call, frames);
    // SAFETY: the record is the call's in its parent's view.
    let (target, record) = (&target, unsafe { records.add(call.call as usize) });
    let this = call_this_in_lane(vm, target, registers.get(call.receiver - parent))
        .expect("a direct-object receiver binds itself");
    // The frame's own window and count: a call through `call` passes past its receiver
    // (`lane_unit::InlinedCall::function_call`).
    // SAFETY: the call's window of `registers` holds its values.
    let passed = unsafe {
        registers
            .0
            .add(usize::from(call.window - parent))
            .cast_const()
    };
    let (callee, _) = push_passed_in_lane::<false, false>(
        cx,
        registers,
        record,
        target,
        passed,
        call.arguments,
        this,
        false,
    );
    // The frame's registers live where it stands, the leave's PC or its inner frame's
    // call; the exit wrote only those (`lane_region`), the rest keep the activation's.
    let at = match depth.checked_sub(1) {
        Some(inner) => frames[chain[inner]].call,
        None => pc,
    };
    restore_frame_registers(code, call, at, run.caller_registers, callee);
    // The activation's records start at the context's base, past any tier prologue its
    // entry record is.
    (callee, unsafe { (*cx).base }, target.view)
}

/// The cache row of the callee `callee` of frame `index`, resolved when the cache has none
/// (`body_inlined_activation_in_lane`).
fn resolve_inlined_target(
    vm: &mut Vm,
    code: &ResidualProgram,
    callee: Value,
    index: usize,
    parent: u16,
    call: crate::compiled::InlinedCall,
    frames: &[crate::compiled::InlinedCall],
) -> ScriptCallTarget {
    vm.script_call_entry(callee)
        // SAFETY: copy the current cache row before any cache mutation.
        .map(|target| unsafe { *target })
        .or_else(|| vm.resolve_call_target_in_lane(code, callee, true))
        .unwrap_or_else(|| panic!("an inlined callee resolves: {:#x} (frame {index} of {}, callee register {}, parent {parent}, function {}, call {})",
            callee.to_bits(), frames.len(), call.callee_register, call.target.function, call.call))
}

/// Writes the values of frame `call`'s own window into `callee`'s registers, keeping the ones the
/// frame's live registers at `at` do not hold (`lane_region`).
fn restore_frame_registers(
    code: &ResidualProgram,
    call: crate::compiled::InlinedCall,
    at: u32,
    caller_registers: u16,
    callee: Registers,
) {
    let live = code.register_root_masks(call.target.function);
    let scratch = usize::from(call.base - caller_registers);
    Vm::scratch_in_lane(scratch, usize::from(call.registers), |register, value| {
        if live.is_none_or(|live| live.is_live(at as usize, register)) {
            callee.set(register, value);
        }
    });
}

/// What an activation carries into the record at `pc` of its function's `view`: the script
/// state, and the accumulator where the record reads one.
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
        carried.acc = Slot::of(registers.get(register));
    }
    carried
}

/// A lane body's call at `call_pc` of the running activation (`lane_region`'s `Call`): the
/// activation `script_call_prove_miss`'s common form makes, then the callee's own lane body. A
/// callee whose body returns completes the call (`call_return::step_activation_return_of`), the result in the
/// call's register; one that leaves, or has no body, leaves the lane at its record in that
/// activation (`LaneContext::callee_resume`). A call the common form does not make misses,
/// before any of its effects.
///
/// # Safety
/// `context` is the running lane's context, whose activation's registers hold the caller's
/// state; nothing the call runs allocates or collects.
/// A lane body's read of a capture `packed` names (depth in its high half, slot in its low),
/// by the lane's own `LoadCapture` lookup (`read_capture_value`): its value, or
/// `Value::DELETED` for none or an uninitialized binding, which leaves the body at the read.
/// `ArgumentsLength` of a lane body's entry function (`lane_arguments_length`): the count a
/// keeping activation kept, else the count an unmaterialized binding answers. `DELETED` where
/// the lane's own handler must read the materialized object, which the body's leave reaches.
pub(crate) unsafe extern "C" fn body_arguments_length_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    slot: u64,
) -> u64 {
    if context == 0 {
        return Value::DELETED.to_bits();
    }
    let cx = context as usize as *mut LaneContext;
    let value = match unsafe { keeping_activation_in_lane(cx) } {
        Some((argc, _)) => Value::integer(i32::from(argc)),
        None => match unsafe { unmaterialized_arguments_in_lane(cx, slot as usize) } {
            Some((_, count)) => Value::number(count as f64),
            None => Value::DELETED,
        },
    };
    value.to_bits()
}

/// `ArgumentGet` of that binding at an integer index a keeping activation kept or an
/// unmaterialized binding holds; any other key leaves at the record.
pub(crate) unsafe extern "C" fn body_argument_get_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    slot: u64,
    index: Value,
) -> u64 {
    if context == 0 {
        return Value::DELETED.to_bits();
    }
    let cx = context as usize as *mut LaneContext;
    if let Some((argc, function)) = unsafe { keeping_activation_in_lane(cx) }
        && let Some(index) = index
            .as_int()
            .and_then(|index| u16::try_from(index).ok())
            .filter(|index| *index < argc)
    {
        // SAFETY: the context's program outlives the lane run, and the keeping activation
        // holds its `argc` values after the function's registers (`staged::call_keeping::keep_passed`).
        let registers = unsafe { &*(*cx).code }
            .function(function as usize)
            .registers;
        return unsafe { (*cx).registers }.get(registers + index).to_bits();
    }
    match unsafe { unmaterialized_arguments_in_lane(cx, slot as usize) } {
        Some((values, count)) => index
            .as_int()
            .and_then(|index| usize::try_from(index).ok())
            .filter(|index| *index < count)
            // SAFETY: `values` holds `count` kept values, and the index is below it.
            .map_or(Value::DELETED, |index| unsafe { *values.add(index) })
            .to_bits(),
        None => Value::DELETED.to_bits(),
    }
}

pub(crate) unsafe extern "C" fn body_capture_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    packed: u64,
) -> u64 {
    if context == 0 {
        return Value::DELETED.to_bits();
    }
    let cx = context as usize as *mut LaneContext;
    let (depth, slot) = ((packed >> u16::BITS) as u16, packed as u16);
    let value = match native_frames::innermost_callee_env(cx) {
        Some(env) => {
            let vm = unsafe { vm(cx) };
            // SAFETY: as `Vm::walked_capture_slots`; no collection runs in the lane.
            vm.walked_capture_slots(env, false, depth)
                .and_then(|(slots, root)| vm.plain_capture(unsafe { &*slots }, root, slot))
        }
        None => read_capture_value::<true>(cx, depth, slot),
    };
    value
        .filter(|value| {
            value.to_bits() & quench_runtime::value::ValueLayout::TAG_MASK
                != quench_runtime::value::ValueLayout::INTERNAL_TAG
        })
        .unwrap_or(Value::DELETED)
        .to_bits()
}

/// A lane body's store of `value` to the capture `packed` names (depth in its high half,
/// slot in its low), by the lane's own stores (`store_own_capture`, else
/// `store_to_capture`): 1 where it stored, else 0, which leaves the body at the store,
/// before it.
///
/// # Safety
/// As `body_capture_in_lane`.
pub(crate) unsafe extern "C" fn body_capture_store_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    packed: u64,
    value: Value,
) -> u64 {
    if context == 0 {
        return 0;
    }
    let cx = context as usize as *mut LaneContext;
    let (depth, slot, value) = ((packed >> u16::BITS) as u16, packed as u16, value);
    let stored = match native_frames::innermost_callee_env(cx) {
        Some(env) => {
            // SAFETY: the context's program outlives the lane run.
            let (code, program) = unsafe { (&*(*cx).code, (*cx).program) };
            store_to_environment(unsafe { vm(cx) }, code, program, env, depth, slot, value)
        }
        None => {
            (depth == 0 && store_own_capture(cx, slot, value))
                || store_to_capture(cx, depth, slot, value)
        }
    };
    u64::from(stored)
}
