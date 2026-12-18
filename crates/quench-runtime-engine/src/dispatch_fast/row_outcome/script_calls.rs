//! The resolutions of the script call misses: `script_call_prove_miss`, `script_call_full_miss`,
//! `script_call_settles_miss` and `script_call_leaf_prove_miss`. Each mirrors its handler in
//! `script_call_misses.rs` / `leaf_calls.rs` on the interpreter-thread branch, decision for decision.

use super::*;
use crate::dispatch_fast::leaf_calls::{leaf_this_in_lane, lane_run_leaf, other_leaf_form};
use crate::dispatch_fast::lane_native_calls::call_window_in_lane;
use crate::dispatch_fast::proof::{self, Why};
use crate::dispatch_fast::script_call_entries::retire_requickens;
use crate::dispatch_fast::this_trust::record_pc;
use quench_edge::Proven;
use quench_facts::call_facts::ArgFactBits;

/// Shift distributing `LaneInstruction` addresses into `CALL_ARGS_SLOTS`.
const CALL_ARGS_ALIGN_SHIFT: u32 = std::mem::align_of::<LaneInstruction>().trailing_zeros();
const CALL_ARGS_MIX_SHIFT: u32 = 12;

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn call_args_slot(address: usize) -> usize {
    ((address >> CALL_ARGS_ALIGN_SHIFT) ^ (address >> CALL_ARGS_MIX_SHIFT))
        & (quench_runtime::vm::engine_types::CALL_ARGS_SLOTS - 1)
}

/// Notes the kinds the arguments of the call record `ip` hold at its miss: the call site's observation
/// (`Vm::observe_call_arguments_bits`) widens through the registry, which retires the compiled callers keyed by it.
/// A widened observation also retires the lane's linked calls, whose keyed callees' facts no longer hold.
///
/// # Safety
/// `cx` is the running lane's context and `ip` a record of its view, with `r` the registers `i` belongs to.
#[cfg_attr(not(quench_unoptimized), inline(always))]
unsafe fn note_call_arguments(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) {
    // SAFETY: the context's VM is the running lane's.
    let vm = unsafe { vm(cx) };
    if !vm.programs.js_jit_lane_methods_enabled() {
        return;
    }
    let key = ip as usize;
    let slot = &vm.lane_stack.call_args_observed[call_args_slot(key)];
    let (noted_key, held) = slot.get();
    if noted_key == key && held == ArgFactBits::NONE {
        return;
    }
    let window = unsafe { call_window_in_lane(r, i) };
    let seen = ArgFactBits::of_words(window.iter().map(|value| value.to_bits()));
    if noted_key == key
        && (held.numbers & seen.numbers) == held.numbers
        && (held.int32s & seen.int32s) == held.int32s
    {
        return;
    }
    // SAFETY: `cx` and `ip` belong to the running lane.
    unsafe { note_call_arguments_miss(cx, ip, key, seen) };
}

#[cold]
#[inline(never)]
unsafe fn note_call_arguments_miss(
    cx: *mut LaneContext,
    ip: Ip,
    key: usize,
    seen: ArgFactBits,
) {
    let pc = unsafe { record_pc(cx, ip) } as u32;
    let function = crate::dispatch_fast::running_function_in_lane(cx);
    // SAFETY: the context's VM is the running lane's; the retirement reads only the lane's linked calls.
    let vm = unsafe { vm(cx) };
    if let Some((widened, updated)) = vm.observe_call_arguments_bits(function, pc, seen) {
        vm.lane_stack.call_args_observed[call_args_slot(key)].set((key, updated));
        if widened {
            retire_requickens(&mut vm.lane_stack.resolved.linked_calls);
        }
    }
}

/// `script_call_prove_miss`: the decision for a call record whose link is unproved or unlinked.
pub(crate) fn resolve_script_call_prove_miss<const ARGC: u16, const PLAIN: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> RowOutcome {
    if !unsafe { hosts_script_calls_in_lane(cx) } {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    }
    // SAFETY: `ip` is the running record of `r`'s registers (`resolve_script_call_prove_miss`'s callers).
    unsafe { note_call_arguments(cx, r, ip, i) };
    let vm = unsafe { vm(cx) };
    let Some(target) = vm.linked_script_call_entry(r.get(Register::from_raw(i.b)), &i.call_link) else {
        return match resolved_call_form(cx, ip, i, r.get(Register::from_raw(i.b))) {
            Some(form) => RowOutcome::Sibling(form),
            None => RowOutcome::Exit(LaneExit::At((ip) as usize)),
        };
    };
    // SAFETY: as `Vm::script_call_entry`; nothing below resolves a target or collects.
    let target = unsafe { &*target };
    let argc = call_argument_count::<ARGC>(i);
    let returns = i.returns_from_frame();
    if let Some((form, proof)) = proof::calls::entry_form(target, argc, returns) {
        hold_linked_call(cx, ip, script_call_row(argc, PLAIN, returns));
        return RowOutcome::Requicken(form, Why::quicken(proof), Then::Sibling(form));
    }
    if returns && !returning_call_admitted(cx) {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    }
    let fits = quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(argc));
    if argc > FIXED_ARGUMENT_COPIES || !fits {
        return RowOutcome::Sibling(lane_row!(script_call_full_miss));
    }
    prove_target::<ARGC, PLAIN>(cx, r, ip, i, target)
}

/// `script_call_prove_miss` past its checks: an entry already proved declined the call, which takes
/// the full form; an unproved entry is proved, and the site's row takes the call.
fn prove_target<const ARGC: u16, const PLAIN: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let (index, resolved) = (link_index(i.call_link.get()), std::ptr::from_ref(target));
    let entry = &mut vm.lane_stack.resolved.script_targets.entries[index];
    debug_assert!(std::ptr::eq(entry, resolved), "the link names the entry it resolved");
    if entry.admission.0 & Admission::UNPROVEN == 0 {
        return match enter_resolved::<DirectForm<ARGC>>(cx, r, ip, i, target, DirectForm::<ARGC>) {
            Some(resumed) => RowOutcome::Resume(resumed),
            None => RowOutcome::Sibling(lane_row!(script_call_full_miss)),
        };
    }
    entry.admission.0 &= !Admission::UNPROVEN;
    debug_assert!(entry.admission == vm.lane_stack.admission, "an admitted entry's word is the lane's");
    // SAFETY: `ip` is this call record of the running region.
    unsafe { prove_plain_link(cx, ip, i) };
    RowOutcome::Sibling(script_call_row(ARGC, PLAIN, i.returns_from_frame()))
}

/// `script_call_full_miss`: the decision of a call the forms decline.
pub(crate) fn resolve_script_call_full_miss(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    if !unsafe { hosts_script_calls_in_lane(cx) } {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    }
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    if constructing_in_lane(vm, callee) {
        return RowOutcome::Sibling(lane_row!(native_call_miss));
    }
    let Some(target) = vm.linked_script_call_entry(callee, &i.call_link) else {
        return match resolved_call_form(cx, ip, i, callee) {
            Some(form) => RowOutcome::Sibling(form),
            None => RowOutcome::Exit(LaneExit::At((ip) as usize)),
        };
    };
    // SAFETY: as `Vm::script_call_entry`; a read resolves no target and collects nothing.
    let target = &unsafe { *target };
    full_form_of(cx, r, ip, i, view, target)
}

/// `script_call_full_miss` past the link: the form the target's entry takes, else the receiver and the value or activation.
fn full_form_of(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    if target.entry == CallEntry::Frame {
        return frame_entry_form(cx, ip, i);
    }
    if let Some(proof) = proof::calls::environment_entry(target) {
        return environment_form(cx, ip, i, proof);
    }
    if target.settles() {
        return RowOutcome::Sibling(lane_row!(script_call_settles_miss));
    }
    if target.forwards() {
        return RowOutcome::Sibling(lane_row!(script_call_keeping_miss));
    }
    let Some(this) = direct_call_this_in_lane(vm, target, r.get(Register::from_raw(i.c))) else {
        return RowOutcome::Sibling(lane_row!(script_call_general_miss));
    };
    value_or_activation(cx, r, ip, i, view, target, this)
}

/// The value a call its target answers in place completes with (`answered_call_in_lane`), else its activation.
fn value_or_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
    this: Value,
) -> RowOutcome {
    let arguments = ImmediateLayout::call_window_base(i.imm());
    let argc = ImmediateLayout::argument_count(i.imm());
    if i.returns_from_frame() && !returning_call_admitted(cx) {
        return RowOutcome::Sibling(lane_row!(script_call_general_miss));
    }
    let value = if body_calls::activation_form(target, argc).is_some() {
        None
    } else {
        let passed = ReadArguments { registers: r, base: arguments, passed: argc };
        // SAFETY: as `call_read_in_lane`.
        unsafe { answered_call_in_lane(cx, ip, target, passed, this) }
    };
    match value {
        Some(value) => RowOutcome::Next(value),
        None => activation_in_place(cx, r, ip, i, view, target, this),
    }
}

/// `script_call_full_miss`'s activation: the general form where the lane cannot take the call (values
/// past the parameters, a full stack, a `with` scope), else the plain entry, after forwarding is simplified.
fn activation_in_place(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
    this: Value,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let arguments = ImmediateLayout::call_window_base(i.imm());
    let argc = ImmediateLayout::argument_count(i.imm());
    let returns = i.returns_from_frame();
    let spills = argc > target.params && !target.drops_extra_arguments();
    if spills || !activation_room_in_lane(vm, target) || vm.scope.with_entered {
        return RowOutcome::Sibling(lane_row!(script_call_general_miss));
    }
    if let Some((row, proof)) = proof::calls::forwarding_simplified(vm, target, i, argc, returns) {
        hold_linked_call(cx, ip, script_call_row(argc, false, returns));
        requicken(cx, ip, row, Why::quicken(proof));
    }
    // SAFETY: the call's window of `r` holds its `argc` values.
    let passed = unsafe { r.0.add(arguments.index()).cast_const() };
    let (registers, base) = LanePlainEntry::<false, false>::new(cx, (r, ip), target, passed, (this, false))
        .enter(argc.min(target.params));
    RowOutcome::Resume(Resumed::At(registers, base, Carried::script_in(cx, view)))
}

/// The form of a call whose target enters a frame: the frame's call form, else the general exit.
fn frame_entry_form(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) -> RowOutcome {
    match frame_call_form(cx, ip, i) {
        Some(row) => RowOutcome::Sibling(row),
        None => RowOutcome::Exit(LaneExit::At((ip) as usize)),
    }
}

/// The form of a call whose target is an environment entry: the site calls that target's form directly from now on.
fn environment_form(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    proof: Proven<quench_edge::EnvironmentEntry>,
) -> RowOutcome {
    let row = call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::ENVIRONMENT as u16 }>();
    hold_linked_call(cx, ip, script_call_row(ImmediateLayout::argument_count(i.imm()), false, i.returns_from_frame()));
    RowOutcome::Requicken(row, Why::quicken(proof), Then::Sibling(lane_row!(script_call_environment_miss)))
}

/// Whether a settling call's target is refused by the lane: its arguments overflow its parameters, it returns
/// into a suspending or unadmitted body, or a `with` scope or a promise lifecycle hook is observed.
fn settling_entry_refused(cx: *mut LaneContext, vm: &Vm, i: &LaneInstruction, target: &ScriptCallTarget) -> bool {
    let returns = i.returns_from_frame();
    ImmediateLayout::argument_count(i.imm()) > target.params
        || (returns && (!returning_call_admitted(cx) || settling_body_suspends(cx, target)))
        || vm.scope.with_entered
        || vm.host.observes_promise_lifecycle()
}

/// `script_call_settles_miss`: the decision of a non-suspending async target; the activation's return
/// settles the call's promise, or the call takes the general path.
pub(crate) fn resolve_script_call_settles_miss(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    let target = vm
        .linked_script_call_entry(callee, &i.call_link)
        .filter(|_| !constructing_in_lane(vm, callee));
    debug_assert!(unsafe { hosts_script_calls_in_lane(cx) } || target.is_none());
    // SAFETY: as `Vm::script_call_entry`; the target is copied before anything allocates.
    let Some(target) = target.map(|target| unsafe { *target }).filter(ScriptCallTarget::settles) else {
        let row = call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>();
        return RowOutcome::Requicken(row, Why::WIDEN, Then::Sibling(lane_row!(script_call_full_miss)));
    };
    if settling_entry_refused(cx, vm, i, &target) {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    }
    if !activation_room_in_lane(vm, &target) {
        return RowOutcome::Frame(script_call_frame_in_lane(ip, usize::from(target.room)));
    }
    let Some(this) = call_this_in_lane(vm, &target, r.get(Register::from_raw(i.c))) else {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    };
    settling_activation(cx, r, ip, i, view, &target, this)
}

/// The root of a settling call's promise, made unless the call's result is awaited (`None` there);
/// `None` where the promise cannot be made.
fn settling_promise_root(
    vm: &mut Vm,
    awaited: bool,
) -> Option<Option<quench_runtime::tier_surface::RootId>> {
    // Without lifecycle hooks the promise's allocation runs no guest code and collects nothing.
    if awaited {
        return Some(None);
    }
    let promise = vm.promise_object().ok()?;
    note_allocation(vm);
    Some(Some(vm.root(promise)))
}

/// The activation of a settling target past its checks. Where the call's result is not awaited, its
/// promise is made first (`SidePayload::Settles` keeps its root).
fn settling_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    view: Carried,
    target: &ScriptCallTarget,
    this: Value,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let awaited = ImmediateLayout::call_result_awaited_in_lane(i.imm());
    let Some(root) = settling_promise_root(vm, awaited) else {
        return RowOutcome::Exit(LaneExit::At((ip) as usize));
    };
    let (registers, base) = if target.settles_in_environment() {
        // SAFETY: the call's window is registers of the running function.
        let passed = unsafe { call_window_in_lane(r, i) };
        match activate_settling_environment(cx, r, ip, target, passed, this) {
            Ok(entered) => entered,
            Err(next) => {
                // A refused activation releases the promise's root before any effect.
                if let Some(root) = root {
                    vm.release_root(root);
                }
                return RowOutcome::Frame(next);
            }
        }
    } else {
        let arguments = ImmediateLayout::call_window_base(i.imm());
        push_activation_in_lane::<false, true>(cx, r, ip, target, arguments, this, false)
    };
    vm.lane_stack.attach_payload(SidePayload::Settles(root));
    RowOutcome::Resume(Resumed::At(registers, base, Carried::script_in(cx, view)))
}

/// `script_call_leaf_prove_miss`: the decision of a leaf site whose link is not proved.
pub(crate) fn resolve_script_call_leaf_prove_miss<const LEAF: u8, const ARGC: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> RowOutcome {
    let vm = unsafe { vm(cx) };
    let callee = r.get(Register::from_raw(i.b));
    let target = vm.linked_script_call_entry(callee, &i.call_link);
    debug_assert!(unsafe { hosts_script_calls_in_lane(cx) } || target.is_none());
    // SAFETY: as `Vm::script_call_entry`; nothing in the leaf resolves a target or collects.
    let Some(target) = target.map(|target| unsafe { &*target }) else {
        return RowOutcome::Sibling(lane_row!(script_call_full_miss));
    };
    if target.entry != CallEntry::leaf(LEAF) {
        return leaf_other_form::<ARGC>(cx, r, ip, i, target);
    }
    prove_leaf(vm, i, target);
    // A proved leaf site is one its function's inlined view may splice in (N7a).
    crate::dispatch_fast::inlined_views::note_leaf_site(cx, ip);
    let Some(this) = leaf_this_in_lane(vm, target, LEAF, r.get(Register::from_raw(i.c))) else {
        return RowOutcome::Sibling(lane_row!(script_call_full_miss));
    };
    debug_assert!(!crosses_in_lane::<true>(cx, target));
    let Some(argc) = leaf_window_argc(vm, target, ARGC) else {
        return RowOutcome::Sibling(lane_row!(script_call_full_miss));
    };
    vm.programs.record_js_jit_lane_entry(target.program(), target.function);
    // SAFETY: the target is the running program's admitted leaf of form `LEAF`, whose window takes
    // `argc` values and the stack holds.
    let (registers, base) = unsafe { lane_run_leaf::<LEAF>(cx, r, ip, i, target, this, argc) };
    RowOutcome::Resume(Resumed::At(registers, base, Carried::script(cx)))
}

/// `script_call_leaf_prove_miss` at a site meeting another callee: a plain activation enters in place,
/// another leaf form takes the call through its own row, any other callee the full form.
fn leaf_other_form<const ARGC: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
    target: &ScriptCallTarget,
) -> RowOutcome {
    if target.entry != CallEntry::Activates {
        return RowOutcome::Sibling(other_leaf_form::<ARGC>(target.entry));
    }
    // The argument count is the record's, so the fit is tested per call here, not in the direct form.
    let fits = quench_runtime::staged::call::concrete_fits(u64::from(target.params), u64::from(call_argument_count::<ARGC>(i)));
    if !fits {
        return RowOutcome::Sibling(lane_row!(script_call_full_miss));
    }
    match enter_resolved::<DirectForm<ARGC>>(cx, r, ip, i, target, DirectForm::<ARGC>) {
        Some(resumed) => RowOutcome::Resume(resumed),
        None => RowOutcome::Sibling(lane_row!(script_call_full_miss)),
    }
}

/// The proof of a leaf site's entry: its `Admission::UNPROVEN` clears.
fn prove_leaf(vm: &mut Vm, i: &LaneInstruction, target: &ScriptCallTarget) {
    let (index, resolved) = (link_index(i.call_link.get()), std::ptr::from_ref(target));
    let entry = &mut vm.lane_stack.resolved.script_targets.entries[index];
    debug_assert!(std::ptr::eq(entry, resolved), "the link names the entry it resolved");
    entry.admission.0 &= !Admission::UNPROVEN;
    debug_assert!(entry.admission == vm.lane_stack.admission, "an admitted entry's word is the lane's");
}
