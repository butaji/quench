//! The resolution of `script_construct_miss` (`new` of a target the lane constructs in place),
//! mirroring `native_call_misses.rs` on the interpreter-thread branch.

use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;

/// `script_construct_miss`: the decision of a `new`, planned, keeping, built in place, or sent away.
pub(crate) fn resolve_script_construct_miss(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> CallOutcome {
    let vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    // Under a pending construction no cached target admits the construction (`LaneStack::set_refused`).
    let admits = quench_runtime::staged::call_construct::concrete_admits_construct(
        unsafe { (*cx).script_calls },
        unsafe { (*cx).script_constructs },
        vm.lane_stack.refuses(),
    );
    if !admits {
        return CallOutcome::Exit(LaneExit::At((ip) as usize));
    }
    // A construction inside a leaf is the activation its call would have pushed.
    materialize_running_leaf_in_lane(cx);
    let entry = if constructing_in_lane(vm, callee) {
        None
    } else {
        vm.script_call_entry(callee).or_else(|| vm.cross_call_entry(callee))
    };
    let Some(entry) = entry else {
        return uncached_construct(cx, callee);
    };
    // SAFETY: as `Vm::script_call_entry`; the planned construction resolves no target, and any other
    // path copies the target first.
    let target = unsafe { &*entry };
    if !target.constructs() {
        return CallOutcome::Sibling(lane_row!(native_construct_miss));
    }
    construct_of(cx, r, ip, i, view, callee, target)
}

/// `script_construct_miss` of a constructing target: its plan, its keeping form, or its receiver built
/// here and its activation.
fn construct_of(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    callee: Value,
    target: &ScriptCallTarget,
) -> CallOutcome {
    let vm = unsafe { vm(cx) };
    if target.initializes() && finishes_construction_in_lane(cx, i) {
        if let Some(this) = planned_construction_in_lane(vm, callee, r, i) {
            return planned_construction(cx, ip, i, callee, target, this);
        }
    }
    let target = *target;
    if target.forwards() {
        return keeping_construction();
    }
    let Some((this, initialized)) = built_receiver(cx, r, i, callee, &target) else {
        return CallOutcome::Exit(LaneExit::At((ip) as usize));
    };
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    if initialized {
        // The body completed with `undefined`, so [[Construct]] yields the receiver.
        if let Some(outcome) = initialized_completion(cx, ip, i, this) {
            return outcome;
        }
    }
    construct_activation(cx, r, ip, i, view, &target, this)
}

/// A planned construction, the common `new C(...)` or `return new C(...)`: the receiver is the finished
/// object and the body completed with `undefined`. Later runs of the site try the plan first.
fn planned_construction(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    callee: Value,
    target: &ScriptCallTarget,
    this: Value,
) -> CallOutcome {
    let vm = unsafe { vm(cx) };
    // Allocating the receiver can make a collection due.
    note_allocation(vm);
    // The site notes its callee, which a body reads to keep the receiver as its field values.
    let binding = crate::compiled::CalleeBinding::Identity(callee);
    let call_target = crate::compiled::CallTarget { callee: binding, function: target.function };
    // SAFETY: `ip` is a call record of the running view.
    vm.note_site_callee(unsafe { &(*ip).call_link }, call_target);
    if !i.returns_from_frame() {
        let row = protocol_handler::<
            { quench_runtime::bytecode::CONSTRUCT_ROW as u16 },
            ACC_NONE,
            { protocol_family::CONSTRUCT | protocol_misses::construct::PLANNED_CONSTRUCT as u16 },
        >();
        requicken(cx, ip, row, rewrite::Rule::Quicken);
        return CallOutcome::Next(this);
    }
    let row = protocol_handler::<
        { quench_runtime::bytecode::CONSTRUCT_ROW as u16 },
        ACC_NONE,
        { protocol_family::CONSTRUCT | protocol_misses::construct::PLANNED_CONSTRUCT_RETURNED as u16 },
    >();
    requicken(cx, ip, row, rewrite::Rule::Quicken);
    match complete_activation_in_lane(cx, ip, this) {
        Some(resumed) => CallOutcome::Resume(resumed),
        None => CallOutcome::Frame(frame_return(vm, ip, this)),
    }
}

/// `script_construct_miss` of a callee with no cached target: the construction retries as
/// `script_construct_miss` where the callee constructs, else as `native_construct_miss`.
fn uncached_construct(cx: *mut LaneContext, callee: Value) -> CallOutcome {
    let constructs = script_target_in_lane(cx, callee).is_some_and(|target| target.constructs());
    if constructs {
        CallOutcome::Sibling(lane_row!(script_construct_miss))
    } else {
        CallOutcome::Sibling(lane_row!(native_construct_miss))
    }
}

/// `script_construct_miss` of a forwarding target: the keeping construction, which the record moves to.
fn keeping_construction() -> CallOutcome {
    let row = protocol_handler::<
        { quench_runtime::bytecode::CONSTRUCT_ROW as u16 },
        ACC_NONE,
        { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT_KEEPING as u16 },
    >();
    let after = lane_row!(script_construct_keeping_miss);
    CallOutcome::Requicken(row, rewrite::Rule::Quicken, Then::Sibling(after))
}

/// The completion of a construction whose body initialized its receiver, which [[Construct]] yields:
/// the record's value, or the frame's return. `None` where the frame's own construct is not admitted,
/// and the construction's activation goes on.
fn initialized_completion(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction, this: Value) -> Option<CallOutcome> {
    if !i.returns_from_frame() {
        return Some(CallOutcome::Next(this));
    }
    if let Some(resumed) = complete_activation_in_lane(cx, ip, this) {
        return Some(CallOutcome::Resume(resumed));
    }
    if !returning_call_admitted(cx) {
        return None;
    }
    let vm = unsafe { vm(cx) };
    Some(CallOutcome::Frame(frame_return(vm, ip, this)))
}

/// The receiver a construction allocates, and whether its body already initialized it.
fn built_receiver(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
    callee: Value,
    target: &ScriptCallTarget,
) -> Option<(Value, bool)> {
    let vm = unsafe { vm(cx) };
    if !target.initializes() {
        return vm.inline_construct_receiver(callee).map(|this| (this, false));
    }
    match planned_construction_in_lane(vm, callee, r, i) {
        Some(this) => Some((this, true)),
        // SAFETY: the context's program outlives the lane run.
        None => {
            let code = unsafe { &*(*cx).code };
            let argument = construct_argument_in_lane(r, i);
            initialize_fields_in_lane(vm, code, callee, callee, target.function, argument)
        }
    }
}

/// The construction's activation: its environment form, or the plain one with the receiver `this`.
fn construct_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
    this: Value,
) -> CallOutcome {
    let activated = if target.constructs_in_environment() {
        // SAFETY: the construction's arguments are a window of the running function's registers.
        let passed = unsafe { window_in_lane(r, i.c, i) };
        let mut call = LaneEnvironmentCall { cx, r, ip, target, passed, this, constructs: true };
        step_activation_of(&mut Concrete::new(std::ptr::null()), &mut call, ())
    } else {
        let mut call = LanePlainActivation::new(cx, r, ip, target, i.c, (this, true));
        step_activation_of(&mut Concrete::new(std::ptr::null()), &mut call, ())
    };
    CallOutcome::Resume(Resumed::of_activation(activated, Carried::script_in(cx, view)))
}
