//! A lane body's host steps (`Operation::host_step`: the value steps, `ForInNext`, a `Binary`, the
//! environment, arguments and global-name steps), the one helper a row's slow
//! case calls: it makes the step by the interpreter's own definition (`Vm::call_out_row`), as
//! `step_beside_activations_in_lane` does for a frameless activation, and continues, so no such
//! record hands its body back.
use super::body_calls::left_at;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

#[path = "vm_steps/activation_steps.rs"]
mod activation_steps;
#[path = "vm_steps/call_outs.rs"]
mod call_outs;
pub(crate) use activation_steps::raised_step_status;
use activation_steps::{activation_step_in, owner_record_step};
pub(crate) use call_outs::vm_operation_step;

/// `step` with the context of the running body, `context` the running lane's (`native_frames::in_innermost_frame`), then the
/// heap bases its rows and the loop region the lane runs read through their payloads reloaded: the step may have allocated or run guest code.
unsafe fn stepped(context: u64, step: impl FnOnce(*mut LaneContext) -> u64) -> u64 {
    let cx = context as usize as *mut LaneContext;
    let status = native_frames::in_innermost_frame(cx, || step(cx));
    unsafe {
        refresh_body_bases(context);
        refresh_region_bases_of(context)
    };
    status
}

/// `+` of the record at `call_pc` whose operands are registers holding strings (or Numbers, one a
/// string) as `Vm::primitive_concatenation` defines it: `LANE_CALL_COMPLETED` with the result in
/// its register, or `LANE_CALL_MISSED` before any effect where the operands are no such pair
/// (guest code never runs, so the body is never left).
#[unsafe(export_name = "quench_lane_body_string_concat")]
pub(crate) unsafe extern "C" fn body_string_concat(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let cx = context as usize as *mut LaneContext;
    let vm = unsafe { vm(cx) };
    let r = unsafe { (*cx).registers };
    // Read where it is (no spill, one-frame-one-call.md F4).
    let function = match vm.lane_stack.top_frame() {
        Some(activation) => activation.function(),
        None => vm.frames[unsafe { (*cx).frame() }].function,
    };
    // SAFETY: the context's program outlives the lane run.
    let body = unsafe { &*(*cx).code }.function(function as usize);
    let instruction = body.widened(body.code[call_pc as usize]);
    let [Some(left), Some(right)] = [instruction.operand_b(), instruction.operand_c()]
        .map(|operand| operand.register_index().map(|register| r.get(register)))
    else {
        return LANE_CALL_MISSED;
    };
    match concat_value(cx, left, right) {
        Some(value) => {
            r.set(instruction.result_register(), value);
            LANE_CALL_COMPLETED
        }
        None => LANE_CALL_MISSED,
    }
}

/// The record at `call_pc`, an instruction whose general step only continues, jumps or throws
/// (`Op::steps_in_body`: the lane's own in-place steps and those that may replace the frame's
/// environment), or a call form that is not a plain call or a construction over registers
/// (`Op::makes_script_call`: the callee runs as it does for any call a helper makes, the body's
/// activation not pushed, so its result is the step's), made by that step on the running frame as
/// `general_step_in_lane` makes it: `LANE_CALL_COMPLETED` with its effects in the frame,
/// `LANE_CALL_BRANCHED` where it also took its conditional jump (`ForInNext` past its last key),
/// or `LANE_CALL_MISSED` where it raised (the error stashed for the general path to raise at the
/// record, which is how a body's `throw` ends it) or where the record is no such step; nothing ran
/// then. Where the body has no frame of its own (a native callee's activation) a step that needs
/// one makes the activations frames and leaves past it (`frames_step_in`, `LANE_CALL_LEFT`). The step may have
/// replaced the frame's environment, so the lane's capture caches, which name the old one, are
/// dropped after it (`clone_env`). The step runs as `stepped` runs one.
///
/// # Safety
/// `context` is the running lane's, and `call_pc` a record of its running body.
#[unsafe(export_name = "quench_lane_body_general_step")]
pub(crate) unsafe extern "C" fn body_general_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED;
    unsafe { body_step(context, call_pc, |cx| body_general_step_in(cx, call_pc)) }
}

/// The register or constant operation of a body. Resolve the record only after the
/// running activation owns the context, as a frameless leaf still has its caller on top.
///
/// # Safety
/// As `body_general_step`.
#[unsafe(export_name = "quench_lane_body_value_step")]
pub(crate) unsafe extern "C" fn body_value_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    // SAFETY: the running activation's record and registers belong to the same body.
    unsafe {
        body_step(context, call_pc, |cx| {
            let body = running_body_in_lane(cx);
            let record = body.widened(body.code[call_pc as usize]);
            super::value_steps::activation_value_step(cx, call_pc, record)
                .unwrap_or(crate::compiled::LANE_CALL_MISSED)
        })
    }
}

/// Pure comparisons need no frame transition. All other steps share the same
/// activation, recovery and heap refresh protocol.
///
/// # Safety
/// As `body_general_step`.
unsafe fn body_step(context: u64, call_pc: u64, step: impl FnOnce(*mut LaneContext) -> u64) -> u64 {
    // An ahead body runs from its entry trampoline with no lane run to step in: it leaves at the
    // record, which the entry's per-PC fallback executes (`lane_body_run`).
    if context == 0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    // A comparison jump a pure decision settles (an image body's `!=` of two objects through a Number row) runs no
    // guest code and moves nothing: no step, no base to refresh.
    if let Some(status) =
        unsafe { decided_compare_jump(context as usize as *mut LaneContext, call_pc) }
    {
        return status;
    }
    unsafe { stepped(context, step) }
}

/// The owner step of the record at `call_pc` (`Op::steps_on_owner`), which a b-jit row makes in place of the general step
/// (`LaneHelper::OwnerStep`): over the activation's window (`owner_step_in`), else the frame (`Vm::owner_step`).
///
/// # Safety
/// As `body_general_step`.
#[unsafe(export_name = "quench_lane_owner_step")]
pub(crate) unsafe extern "C" fn owner_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED;
    // As `body_general_step`: an ahead body has no lane run, so the record is the interpreter's.
    if context == 0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    let cx = context as usize as *mut LaneContext;
    let mut read = true;
    let status = native_frames::in_innermost_frame(cx, || {
        unsafe { outer_capture_read(cx, call_pc) }.unwrap_or_else(|| {
            read = false;
            unsafe { owner_record_step(cx, call_pc) }
        })
    });
    // As `stepped`, but a capture read runs no guest code and allocates nothing: no base moved.
    if !read {
        unsafe {
            refresh_body_bases(context);
            refresh_region_bases_of(context)
        };
    }
    status
}

/// The capture read at `call_pc` past the running function's own scope (a b-jit row decodes only depth
/// zero), made as the owner step makes it first (`Vm::direct_capture`) from the environment of the scope that
/// step reads (`scoped_names::running_environment`): the walk through function layers to a slot that holds
/// its binding, which runs no guest code and allocates nothing, so the step's frame bookkeeping is not needed
/// (lodash-collections: 238K owner steps of ~930 instructions, its compiled comparator slower than the
/// interpreter). `LANE_CALL_COMPLETED` with the value in its register; `None` where the record is no such
/// read or the walk declines (a `with` layer, a dead zone, a projected root slot): the owner step decides.
///
/// # Safety
/// As `body_general_step`, with the innermost body's state in `cx` (`native_frames::in_innermost_frame`).
unsafe fn outer_capture_read(cx: *mut LaneContext, call_pc: u64) -> Option<u64> {
    let body = running_body_in_lane(cx);
    let record = body.widened(body.code[call_pc as usize]);
    if record.returns_from_frame() {
        return None;
    }
    let operation = quench_runtime::staged::Operation::<(), ()>::decode(
        record,
        quench_runtime::staged::DecodeContext::EMPTY,
    );
    let (destination, (depth, slot), _) =
        quench_runtime::staged::meaning_facts::capture_read(operation.as_ref())?;
    let (env, captured) = super::scoped_names::running_environment(cx);
    let vm = unsafe { vm(cx) };
    let (slots, root) = vm.environment_capture_slots(env, captured, depth)?;
    let value = vm.owned_capture(slots, root, slot)?;
    unsafe { (*cx).registers }.set(destination, value);
    Some(crate::compiled::LANE_CALL_COMPLETED)
}

/// `lane_body_step` for a row the planner packed (`LaneHelper::StepPacked`, packed `CallRow::Helper`): its family
/// runs the instruction the planner decoded, `first` and `imm` (`family_helpers::direct`), where it can; else the
/// general step, which decodes the record at `call_pc` as `lane_body_step` does.
///
/// # Safety
/// As `lane_body_step`, and `first` and `imm` are the packed words of the record at `call_pc`.
#[unsafe(export_name = "quench_lane_body_step_packed_in_lane")]
pub(crate) unsafe extern "C" fn body_step_packed_in_lane(
    vm: u64,
    residual: u64,
    context: u64,
    call_pc: u64,
    first: u64,
    imm: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED;
    // As `body_general_step`: an ahead body has no lane run, so the record is the interpreter's.
    if context == 0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    let cx = context as usize as *mut LaneContext;
    // SAFETY: the caller's contract.
    if let Some(status) = unsafe { family_helpers::direct(cx, first, imm) } {
        return status;
    }
    unsafe { body_general_step(vm, residual, context, call_pc) }
}

/// Publishes the receiver of frame `frame` after a step that bound it, as `super()` does.
fn publish_bound_this(vm: &mut Vm, frame: usize) {
    // The step bound the frame's `this` (`super()`): the rows that read the receiver take the payload's.
    let this = vm.current_this(frame).unwrap_or(Value::DELETED);
    vm.publish_body_receiver(this);
}

/// `body_general_step` with the context of the running body, which a native callee's frame made the
/// innermost (`native_frames::in_innermost_frame`). Where the body runs as lane activations (a native
/// callee, a lane callee) the steps that have no frame to run in take the value step's form, which
/// reads the operands from the activation's registers, the local, capture and name steps the owner step's, which
/// runs over the activation's window (`owner_step_in`), and the steps that need a frame the frames step's, which
/// makes the activations frames (`lane_body_value_step_in`, `frames_step_in`).
///
/// # Safety
/// As `body_general_step`.
unsafe fn body_general_step_in(cx: *mut LaneContext, call_pc: u64) -> u64 {
    use crate::compiled::LANE_CALL_MISSED;
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run, and `call_pc` is a record of the running frame's function.
    if vm.lane_stack.has_frames() {
        return unsafe { activation_step_in(cx, call_pc) };
    }
    let (code, frame, ip) = unsafe {
        (
            &*(*cx).code,
            (*cx).frame(),
            (*cx).base.add(call_pc as usize),
        )
    };
    let function = code.function(vm.frames[frame].function as usize);
    // A returning record (`return a + b`) is made as the step that writes its result register: the body's
    // own `Return` row completes the activation with it.
    let instruction = function
        .widened(function.code[call_pc as usize])
        .without_return();
    // A value step (an operator or a comparison jump) is an image body's guard miss: the frame's own step makes it.
    let value_step = instruction.op().value_step().is_some() && instruction.result_flags() == 0;
    if !(instruction.op().steps_in_body() || instruction.op().makes_script_call() || value_step) {
        return LANE_CALL_MISSED;
    }
    unsafe { in_frame_step_status(cx, frame, ip, instruction, call_pc as usize + 1) }
}

/// The status of the record `instruction` at `ip`, made in place on frame `frame` as `body_general_step_in`
/// makes it: `LANE_CALL_BRANCHED` where the step took the jump it made, else `LANE_CALL_COMPLETED`, or
/// `LANE_CALL_MISSED` where it raised.
///
/// # Safety
/// As `body_general_step`; `frame` is the running frame and `ip` its record.
unsafe fn in_frame_step_status(
    cx: *mut LaneContext,
    frame: usize,
    ip: Ip,
    instruction: WideInstruction,
    following: usize,
) -> u64 {
    use crate::compiled::{LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let branched = in_place_in_lane(cx, ip, |vm, code| {
        let mut next = following;
        vm.step(code, frame, instruction, &mut next, false)
            .map(|result| {
                debug_assert!(
                    matches!(result, StepResult::Continue),
                    "an in-place step only continues"
                );
                next != following
            })
    });
    if branched.is_some() && (instruction.op().binds_this() || instruction.writes_current_this()) {
        publish_bound_this(unsafe { vm(cx) }, frame);
    }
    // The dropped caches are derived again where the lane next needs them.
    handler_edges::drop_environment_caches(cx);
    branched.map_or(LANE_CALL_MISSED, |branched| {
        if branched {
            LANE_CALL_BRANCHED
        } else {
            LANE_CALL_COMPLETED
        }
    })
}

/// The allocation of the record at `call_pc`, a fixed-shape object the record defines (`Step::Allocate`): its value is
/// written to the record's destination, `LANE_CALL_MISSED` where the lane's allocator declines, and the record is
/// the interpreter's to make.
#[unsafe(export_name = "quench_lane_allocate_step_in_lane")]
pub(crate) unsafe extern "C" fn allocate_step_in_lane(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED;
    if context == 0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    unsafe { stepped(context, |cx| allocate_into_lane(cx, call_pc)) }
}

/// `allocate_step_in_lane` with the context of the running body (`native_frames::in_innermost_frame`).
///
/// # Safety
/// As `allocate_step_in_lane`.
unsafe fn allocate_into_lane(cx: *mut LaneContext, call_pc: u64) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let r = unsafe { (*cx).registers };
    let body = running_body_in_lane(cx);
    let instruction = body.widened(body.code[call_pc as usize]);
    let Some((destination, allocation)) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    else {
        return LANE_CALL_MISSED;
    };
    let Some(value) = (unsafe { super::lane_frame::allocation_in_lane(cx.cast(), r, allocation) })
    else {
        return LANE_CALL_MISSED;
    };
    // SAFETY: the allocation ran no guest code, so the lane's register file is `r`'s still.
    unsafe { (*cx).registers }.set(destination, value);
    LANE_CALL_COMPLETED
}

/// The `JumpBinaryFalse` record at `call_pc` of the running body where its relation plan (`Vm::relation_without_guest`) decides it over its
/// register and constant operands: `LANE_CALL_COMPLETED` where the comparison holds (the record falls through),
/// `LANE_CALL_BRANCHED` where it does not (the record jumps); `None` for any other record or pair, which the
/// general step makes.
///
/// It runs before any frame is linked or made the context's (`native_frames::in_innermost_frame`), so the operands
/// are read from the running body's own window: a native callee's frame, linked or not, where one runs on top (the
/// context still holds the activation the lane's native code was entered in, whose registers are another call's:
/// earley-boyer's `lst1 === null` read its caller's `lst1`), else the context's registers. A native frame's
/// comparison over a local operand, which the context's environment would answer, is the general step's.
///
/// # Safety
/// As `body_general_step`.
unsafe fn decided_compare_jump(cx: *mut LaneContext, call_pc: u64) -> Option<u64> {
    // A body entered as a frameless leaf (`enter_cell_body_in_lane`) runs before its activation is made: the
    // running function is still its caller's, whose record at `call_pc` is another instruction
    // (typescript-lib's `(e,t)=>processRootFile(...)` skipped its `LoadCapture` as its caller's comparison).
    // The general step materializes the leaf first.
    // SAFETY: the running lane's context.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    let instruction = compare_jump_record(running_body_in_lane(cx), call_pc)?;
    let r = unsafe { compare_operand_registers(cx, instruction) }?;
    let holds = unsafe { compare_jump_holds(cx, instruction, r) }?;
    Some(if holds {
        crate::compiled::LANE_CALL_COMPLETED
    } else {
        crate::compiled::LANE_CALL_BRANCHED
    })
}

/// The record at `call_pc` of `body` where it is a comparison jump with no result (`staged::compare_jump`).
fn compare_jump_record(
    body: &quench_runtime::bytecode::Function,
    call_pc: u64,
) -> Option<WideInstruction> {
    let instruction = body.widened(*body.code.get(call_pc as usize)?);
    (quench_runtime::staged::compare_jump(instruction.op())
        && instruction.result_flags() == 0)
        .then_some(instruction)
}

/// The registers a comparison jump reads its operands from: the running native callee's frame when one is
/// on top of the lane (`None` where a local operand is among them, which the context's environment would
/// answer), else the context's registers.
///
/// # Safety
/// `cx` is the running lane's context.
unsafe fn compare_operand_registers(
    cx: *mut LaneContext,
    instruction: WideInstruction,
) -> Option<Registers> {
    let stack = &unsafe { vm(cx) }.lane_stack;
    if stack.top_is_native() || stack.top_native().is_some() {
        let local = |encoded: u16| {
            quench_runtime::bytecode::Operand(encoded).kind()
                == Some(quench_runtime::bytecode::OperandKind::Local)
        };
        if local(instruction.operand_b().0) || local(instruction.operand_c().0) {
            return None;
        }
        Some(Registers(stack.top_frame()?.window_ptr()))
    } else {
        Some(unsafe { (*cx).registers })
    }
}

/// Whether the comparison jump `instruction` holds over its operands in registers `r`, `None` where
/// its operator's relation plan (`Vm::relation_without_guest`) does not decide.
///
/// # Safety
/// As `compare_operand_registers`.
unsafe fn compare_jump_holds(
    cx: *mut LaneContext,
    instruction: WideInstruction,
    r: Registers,
) -> Option<bool> {
    let (left, right) = (
        operand_value_in_lane(cx, r, instruction.operand_b().0)?,
        operand_value_in_lane(cx, r, instruction.operand_c().0)?,
    );
    unsafe { vm(cx) }.relation_without_guest(instruction.binary_operator_field(), left, right)
}

// The step call-outs the compiled tiers declare by symbol (`compiled::lane_interface`), checked here
// against the one signature they are called with.
const _: [crate::compiled::lane_interface::StepCallOut; 9] = [
    body_general_step, body_value_step, vm_operation_step, allocate_step_in_lane, owner_step, body_string_concat,
    region_call_in_lane, body_call_helper, body_construct_helper,
];
const _: crate::compiled::lane_interface::PackedStepCallOut = body_step_packed_in_lane;
