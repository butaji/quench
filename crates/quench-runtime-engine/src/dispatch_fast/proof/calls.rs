//! Proving functions of calls facts: each performs the engine's lookup and hands its answer to the edge, which
//! returns `Proven` only when the lookup answered. The side-effecting links (a callee's identity, a plain link) are
//! actions, not facts: they act, and the row they install is taken with `Why::INSTALL`.

use super::*;
use crate::dispatch_fast::*;
use crate::dispatch_fast::edge_reads::EdgeReads;
use quench_edge::{
    self as edge, BooleanTable, CompareTable, CrossAdmitted, CrossEntry, EntryFormTable, Found, ForwardedTable,
    FrameCallTable, NativeCallee, NullishTable, prove_found,
};
use quench_runtime::bytecode::{Operand, OperandKind};

/// `EntryForm`: the entry of `target` takes a fixed form for a call of `argc` arguments, which is the row returned.
pub(crate) fn entry_form(
    target: &ScriptCallTarget,
    argc: u16,
    returns: bool,
) -> Option<(LaneRow, Proven<Found<EntryFormTable>>)> {
    let row = script_call_misses::entry_call_form(target.entry, argc, returns);
    prove_found(u32::from(argc), row)
}

/// `EnvironmentEntry`: the entry of `target` is `CallEntry::Environment`.
pub(crate) fn environment_entry(target: &ScriptCallTarget) -> Option<Proven<quench_edge::EnvironmentEntry>> {
    edge::prove_environment_entry(target.entry == CallEntry::Environment)
}

/// `ForwardedSimplified`: the entry of `target` forwards its read, which `simplify_forwarding_call` finds
/// polymorphic; the link's entry is then set to `Activates` and the row returned is the plain call.
pub(crate) fn forwarding_simplified(
    vm: &mut Vm,
    target: &ScriptCallTarget,
    call: &LaneInstruction,
    argc: u16,
    returns: bool,
) -> Option<(LaneRow, Proven<Found<ForwardedTable>>)> {
    let row = (target.entry == CallEntry::ForwardsRead)
        .then(|| script_call_misses::simplify_forwarding_call(vm, target, call, argc, returns))
        .flatten();
    prove_found(u32::from(argc), row)
}

/// Links the record `ip`'s call link to `callee`, the identity of `target`'s function: an action, taken once.
pub(crate) fn callee_identity(vm: &Vm, ip: Ip, callee: Value, target: &ScriptCallTarget) {
    let binding = crate::compiled::CalleeBinding::Identity(callee);
    let call_target = crate::compiled::CallTarget { callee: binding, function: target.function };
    // SAFETY: `ip` is a call record of the running view.
    vm.note_site_callee(unsafe { &(*ip).call_link }, call_target);
}

/// `ForwardingTarget`: `target` forwards (`ScriptCallTarget::forwards`).
pub(crate) fn forwarding_target(target: &ScriptCallTarget) -> Option<Proven<quench_edge::ForwardingTarget>> {
    edge::prove_forwarding_target(target.forwards())
}

/// Proves the record's call link plain: an action that sets the record's `PLAIN_LINK` bit.
///
/// # Safety
/// `ip` is a call record of the running region.
pub(crate) unsafe fn plain_link(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    // SAFETY: the function's contract.
    unsafe { lane_records::prove_plain_link(cx, ip, i) };
}

/// Whether a comparison's left operand is a register (the form every comparison jump row takes).
fn register_left(left: Operand) -> bool {
    left.kind() == Some(OperandKind::Register)
}

/// `NullishJump`: the left operand is a register and `constant` is `null` or `undefined` under `operator`.
pub(crate) fn nullish_jump<const BACKWARD: bool>(
    operator: u32,
    left: Operand,
    constant: Option<Value>,
) -> Option<(LaneRow, Proven<Found<NullishTable>>)> {
    let row = register_left(left)
        .then(|| lane_frame::compare_flags::nullish_jump_row::<BACKWARD>(operator, constant?))
        .flatten();
    prove_found(operator, row)
}

/// `BooleanJump`: the left operand is a register and `constant` is a Boolean under `operator`.
pub(crate) fn boolean_jump<const BACKWARD: bool>(
    operator: u32,
    left: Operand,
    constant: Option<Value>,
) -> Option<(LaneRow, Proven<Found<BooleanTable>>)> {
    let row = register_left(left)
        .then(|| lane_frame::compare_flags::boolean_jump_row::<BACKWARD>(operator, constant?))
        .flatten();
    prove_found(operator, row)
}

/// `CompareJump`: `compare_jump_row` forms the instance of `operator` over `left` and `right`.
pub(crate) fn compare_jump<const BACKWARD: bool>(
    operator: u32,
    left: Operand,
    right: Operand,
) -> Option<(LaneRow, Proven<Found<CompareTable>>)> {
    let row = lane_frame::compare_jumps::compare_jump_row::<BACKWARD>(operator, left, right);
    prove_found(operator, row)
}

/// `CrossEntry`: the callee has a cross-program entry in the lane's cross targets.
pub(crate) fn cross_entry(vm: &Vm, callee: Value) -> Option<Proven<CrossEntry>> {
    edge::prove_cross_entry(&EdgeReads(vm), callee.to_bits())
}

/// `CrossAdmitted`: cached calls are admitted: the lane is neither refused nor running without script hosts.
pub(crate) fn cross_admitted(vm: &Vm) -> Option<Proven<CrossAdmitted>> {
    edge::prove_cross_admitted(&EdgeReads(vm), ())
}

/// `NativeCallee`: `callee` is a native function, whose `Native` the value returned names.
pub(crate) fn native_callee(vm: &Vm, callee: Value) -> Option<(Native, Proven<NativeCallee>)> {
    let (code, proof) = edge::prove_native_callee(&EdgeReads(vm), callee.to_bits())?;
    Some((Native::from_code(code as u16)?, proof))
}

/// `FrameCallForm`: `frame_call_row` forms the frame call row of record `i`.
pub(crate) fn frame_call(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proven<Found<FrameCallTable>>)> {
    let row = async_and_frame_calls::frame_calls::frame_call_row(cx, i);
    prove_found(i.imm(), row)
}
