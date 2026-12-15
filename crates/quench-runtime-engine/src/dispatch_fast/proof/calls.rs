//! Proving functions of calls facts: each performs the test that establishes its fact and returns
//! `Proved` only when it holds.

use super::*;
use crate::dispatch_fast::*;

/// The linked callee's entry takes the row `entry_call_form` names for the call's argument count and return.
#[derive(Clone, Copy)]
pub(crate) struct EntryForm;
impl Fact for EntryForm {}

/// `EntryForm`: the entry of `target` takes a fixed form for a call of `argc` arguments, which is the row returned.
pub(crate) fn entry_form(target: &ScriptCallTarget, argc: u16, returns: bool) -> Option<(LaneRow, Proved<EntryForm>)> {
    let row = script_call_misses::entry_call_form(target.entry, argc, returns)?;
    Some((row, Proved::holds()))
}

/// The linked callee's entry is the environment entry.
#[derive(Clone, Copy)]
pub(crate) struct EnvironmentEntry;
impl Fact for EnvironmentEntry {}

/// `EnvironmentEntry`: the entry of `target` is `CallEntry::Environment`.
pub(crate) fn environment_entry(target: &ScriptCallTarget) -> Option<Proved<EnvironmentEntry>> {
    (target.entry == CallEntry::Environment).then(Proved::holds)
}

/// A forwarding call whose method read is polymorphic runs as a plain activation.
#[derive(Clone, Copy)]
pub(crate) struct ForwardedSimplified;
impl Fact for ForwardedSimplified {}

/// `ForwardedSimplified`: the entry of `target` forwards its read, which `simplify_forwarding_call` finds
/// polymorphic; the link's entry is then set to `Activates` and the row returned is the plain call.
pub(crate) fn forwarding_simplified(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    call: &LaneInstruction,
    argc: u16,
    returns: bool,
) -> Option<(LaneRow, Proved<ForwardedSimplified>)> {
    if target.entry != CallEntry::ForwardsRead {
        return None;
    }
    let row = script_call_misses::simplify_forwarding_call(vm, target, call, argc, returns)?;
    Some((row, Proved::holds()))
}

/// The record's call link names the callee's identity.
#[derive(Clone, Copy)]
pub(crate) struct CalleeIdentity;
impl Fact for CalleeIdentity {}

/// `CalleeIdentity`: links the record `ip`'s call link to `callee`, the identity of `target`'s function.
pub(crate) fn callee_identity(vm: &Vm, ip: Ip, callee: Value, target: &ScriptCallTarget) -> Proved<CalleeIdentity> {
    let binding = crate::compiled::CalleeBinding::Identity(callee);
    let call_target = crate::compiled::CallTarget { callee: binding, function: target.function };
    // SAFETY: `ip` is a call record of the running view.
    vm.note_site_callee(unsafe { &(*ip).call_link }, call_target);
    Proved::holds()
}

/// The linked callee's entry forwards its receiver.
#[derive(Clone, Copy)]
pub(crate) struct ForwardingTarget;
impl Fact for ForwardingTarget {}

/// `ForwardingTarget`: `target` forwards (`ScriptCallTarget::forwards`).
pub(crate) fn forwarding_target(target: &ScriptCallTarget) -> Option<Proved<ForwardingTarget>> {
    target.forwards().then(Proved::holds)
}

/// The record's call link is proved plain.
#[derive(Clone, Copy)]
pub(crate) struct PlainLink;
impl Fact for PlainLink {}

/// `PlainLink`: `prove_plain_link` sets the record's `PLAIN_LINK` bit.
///
/// # Safety
/// `ip` is a call record of the running region.
pub(crate) unsafe fn plain_link(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) -> Proved<PlainLink> {
    // SAFETY: the function's contract.
    unsafe { lane_records::prove_plain_link(cx, ip, i) };
    Proved::holds()
}

/// A comparison of a register with the constant `null` or `undefined` (`Comparison::Nullish`).
#[derive(Clone, Copy)]
pub(crate) struct NullishJump;
impl Fact for NullishJump {}

/// `NullishJump`: the left operand is a register and `constant` is `null` or `undefined` under `operator`.
pub(crate) fn nullish_jump<const BACKWARD: bool>(
    operator: u32,
    left: quench_runtime::bytecode::Operand,
    constant: Option<Value>,
) -> Option<(LaneRow, Proved<NullishJump>)> {
    if left.kind() != Some(quench_runtime::bytecode::OperandKind::Register) {
        return None;
    }
    let row = lane_frame::compare_flags::nullish_jump_row::<BACKWARD>(operator, constant?)?;
    Some((row, Proved::holds()))
}

/// A comparison of a register with a constant Boolean (`Comparison::Boolean`).
#[derive(Clone, Copy)]
pub(crate) struct BooleanJump;
impl Fact for BooleanJump {}

/// `BooleanJump`: the left operand is a register and `constant` is a Boolean under `operator`.
pub(crate) fn boolean_jump<const BACKWARD: bool>(
    operator: u32,
    left: quench_runtime::bytecode::Operand,
    constant: Option<Value>,
) -> Option<(LaneRow, Proved<BooleanJump>)> {
    if left.kind() != Some(quench_runtime::bytecode::OperandKind::Register) {
        return None;
    }
    let row = lane_frame::compare_flags::boolean_jump_row::<BACKWARD>(operator, constant?)?;
    Some((row, Proved::holds()))
}

/// A comparison jump whose operator and operand kinds form a comparison instance (`compare_jump_row`).
#[derive(Clone, Copy)]
pub(crate) struct CompareJump;
impl Fact for CompareJump {}

/// `CompareJump`: `compare_jump_row` forms the instance of `operator` over `left` and `right`.
pub(crate) fn compare_jump<const BACKWARD: bool>(
    operator: u32,
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
) -> Option<(LaneRow, Proved<CompareJump>)> {
    let row = lane_frame::compare_jumps::compare_jump_row::<BACKWARD>(operator, left, right)?;
    Some((row, Proved::holds()))
}

/// The callee has a cross-program entry in the lane's cross targets.
#[derive(Clone, Copy)]
pub(crate) struct CrossEntry;
impl Fact for CrossEntry {}

/// `CrossEntry`: `Vm::cross_call_entry` finds `callee`'s entry.
pub(crate) fn cross_entry(vm: &Vm, callee: Value) -> Option<Proved<CrossEntry>> {
    vm.cross_call_entry(callee).is_some().then(Proved::holds)
}

/// Cached calls are admitted: the lane is neither refused nor running without script hosts.
#[derive(Clone, Copy)]
pub(crate) struct CrossAdmitted;
impl Fact for CrossAdmitted {}

/// `CrossAdmitted`: `Admission::admits_across` holds for the lane.
pub(crate) fn cross_admitted(vm: &Vm) -> Option<Proved<CrossAdmitted>> {
    let admits = !vm.lane_stack.refuses() && vm.lane_stack.hosts_script_calls_allowed();
    admits.then(Proved::holds)
}

/// The callee is a native function.
#[derive(Clone, Copy)]
pub(crate) struct NativeCallee;
impl Fact for NativeCallee {}

/// `NativeCallee`: `callee` is a native function, whose `Native` the value returned names.
pub(crate) fn native_callee(vm: &Vm, callee: Value) -> Option<(Native, Proved<NativeCallee>)> {
    let Some(FunctionKind::Native(native)) = vm.function_record(callee).map(FunctionRecord::kind) else {
        return None;
    };
    Some((native, Proved::holds()))
}

/// The record's callee takes a frame call form (`frame_call_row`).
#[derive(Clone, Copy)]
pub(crate) struct FrameCallForm;
impl Fact for FrameCallForm {}

/// `FrameCallForm`: `frame_call_row` forms the frame call row of record `i`.
pub(crate) fn frame_call(cx: *mut LaneContext, i: &LaneInstruction) -> Option<(LaneRow, Proved<FrameCallForm>)> {
    let row = async_and_frame_calls::frame_calls::frame_call_row(cx, i)?;
    Some((row, Proved::holds()))
}
