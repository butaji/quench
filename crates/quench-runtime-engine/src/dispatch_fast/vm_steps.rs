//! A lane body's call-outs (`staged::CallOut`: the value steps, `ForInNext`, a `Binary`, the
//! environment, arguments and global-name steps), the one helper a row's slow
//! case calls: it makes the step by the interpreter's own definition (`Vm::call_out`), as
//! `step_beside_activations_in_lane` does for a frameless activation, and continues, so no such
//! record hands its body back.
use super::*;
use super::body_calls::left_at;
#[allow(unused_imports)]
use crate::ext_traits::*;

#[path = "vm_steps/activation_steps.rs"]
mod activation_steps;
#[path = "vm_steps/comparisons.rs"]
mod comparisons;
pub(crate) use activation_steps::raised_step_status;
use activation_steps::{activation_step_in, owner_record_step};
pub(crate) use comparisons::comparison_decision;

/// The call-out of the record at `call_pc`, its operands read from the running registers:
/// `LANE_CALL_COMPLETED` with the result written to its register, `LANE_CALL_MISSED` where it
/// raised (the error stashed for the general path, which re-runs the record and raises it), or
/// `LANE_CALL_LEFT` where guest code it ran made the lane's activations frames, which leave the
/// body at the next record. A decision (`CallOut::Decide`) completes with `LANE_CALL_HOLDS` where
/// the comparison held.
pub(crate) unsafe extern "C" fn vm_operation_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED; // no lane context
    // An ahead body runs from its entry trampoline, with no lane run to step in: it leaves at
    // the record, which the entry's per-PC fallback executes (as `body_call_helper`).
    if context == 0 {
        return crate::compiled::LANE_CALL_MISSED;
    }
    unsafe { stepped(context, |cx| vm_operation_step_in(cx, call_pc)) }
}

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

/// `vm_operation_step` with the context of the running body, which a native callee's frame made the
/// innermost (`native_frames::in_innermost_frame`).
///
/// # Safety
/// As `vm_operation_step`.
unsafe fn vm_operation_step_in(cx: *mut LaneContext, call_pc: u64) -> u64 {
    let (r, ip) = unsafe { ((*cx).registers, (*cx).base.add(call_pc as usize)) };
    let function = running_function_in_lane(cx);
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let body = code.function(function as usize);
    let instruction = body.widened(body.code[call_pc as usize]);
    let (operation, result) = decode_call_out(code, instruction);
    let operands = operation
        .operands()
        .read(&code.method_arguments, |operand| {
            call_operand_in_lane(cx, r, operand)
        });
    let Some(value) = in_place_in_lane(cx, ip, |vm, code| {
        let site = quench_runtime::vm::call_out::CallSite {
            owner: vm.call_out_owner(operation),
            function,
            resume: call_pc as usize + 1,
        };
        vm.call_out(code, site, operation, operands)
    }) else {
        return raised_step_status(cx, r, ip);
    };
    // Guest code the step ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    if let (Some(value), Some(register)) = (value, result) {
        after.set(register, value);
    }
    if after.0 != r.0 {
        let resume = unsafe { call_out_resume((*cx).base, ip, instruction, operation, value) };
        return left_at(cx, resume, result.and(value).unwrap_or(Value::UNDEFINED));
    }
    call_out_status(operation, value)
}

/// The call-out `instruction` decodes to, and the register its result is written to.
fn decode_call_out(
    code: &quench_runtime::bytecode::ResidualProgram,
    instruction: WideInstruction,
) -> (quench_runtime::staged::CallOut, Option<quench_runtime::bytecode::Register>) {
    quench_runtime::staged::Operation::<(), ()>::decode(
        instruction,
        quench_runtime::staged::DecodeContext::of(code),
    )
    .and_then(|row| row.call_out())
    .expect("a call-out record decodes")
}

/// The status of a call-out that completed over the body's own registers: `LANE_CALL_HOLDS` where it
/// decided a comparison that held, else `LANE_CALL_COMPLETED`.
fn call_out_status(operation: quench_runtime::staged::CallOut, value: Option<Value>) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_HOLDS};
    let holds = matches!(operation, quench_runtime::staged::CallOut::Decide { .. })
        && value == Some(Value::TRUE);
    if holds {
        LANE_CALL_HOLDS
    } else {
        LANE_CALL_COMPLETED
    }
}

/// The instruction a call-out that left the body resumes at: a decision that failed took its jump
/// (`JumpBinaryFalse`), every other call-out the record after `ip`.
///
/// # Safety
/// `base` is the running body's first record, and the jump target is a record of it.
unsafe fn call_out_resume(
    base: Ip,
    ip: Ip,
    instruction: WideInstruction,
    operation: quench_runtime::staged::CallOut,
    value: Option<Value>,
) -> Ip {
    match operation {
        quench_runtime::staged::CallOut::Decide { .. } if value != Some(Value::TRUE) => unsafe {
            base.add(instruction.jump_target() as usize)
        },
        _ => following(ip),
    }
}

/// `+` of the record at `call_pc` whose operands are registers holding strings (or Numbers, one a
/// string) as `Vm::primitive_concatenation` defines it: `LANE_CALL_COMPLETED` with the result in
/// its register, or `LANE_CALL_MISSED` before any effect where the operands are no such pair
/// (guest code never runs, so the body is never left).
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
pub(crate) unsafe extern "C" fn body_general_step(
    _vm: u64,
    _residual: u64,
    context: u64,
    call_pc: u64,
) -> u64 {
    #[cfg(not(feature = "jit"))]
    return crate::compiled::LANE_CALL_MISSED;
    // An ahead body runs from its entry trampoline, with no lane run to step in: it leaves at
    // the record, which the entry's per-PC fallback executes (`lane_body_run`: an ahead body
    // binds no lane context).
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
    // SAFETY: the caller's contract.
    let traced = unsafe { body_leave_trace(context, call_pc) };
    let status = unsafe { stepped(context, |cx| body_general_step_in(cx, call_pc)) };
    report_body_leave(traced, call_pc, status);
    status
}

/// The function, opcode and activation state the `BodyLeave` trace reports for the record at `call_pc`,
/// read before the step runs; `None` while that channel is off.
///
/// # Safety
/// As `body_general_step`.
unsafe fn body_leave_trace(context: u64, call_pc: u64) -> Option<(u32, impl std::fmt::Debug, bool)> {
    quench_runtime::trace::Channel::BodyLeave.on().then(|| {
        let cx = context as usize as *mut LaneContext;
        let function = running_function_in_lane(cx);
        let op = unsafe { &*(*cx).code }
            .function(function as usize)
            .code
            .get(call_pc as usize)
            .map(|word| word.op());
        (function, op, unsafe { vm(cx) }.lane_stack.has_frames())
    })
}

/// Prints the `BodyLeave` trace line of a step that did not complete (`LANE_CALL_COMPLETED`).
fn report_body_leave<O: std::fmt::Debug>(traced: Option<(u32, O, bool)>, call_pc: u64, status: u64) {
    if let Some((function, op, activations)) = traced
        && status != crate::compiled::LANE_CALL_COMPLETED
    {
        eprintln!(
            "QUENCH_CALL_STATUS helper=step function={function} pc={call_pc} op={op:?} activations={activations} status={status}"
        );
    }
}

/// The owner step of the record at `call_pc` (`Op::steps_on_owner`), which a b-jit row makes in place of the general step
/// (`LaneHelper::OwnerStep`): over the activation's window (`owner_step_in`), else the frame (`Vm::owner_step`).
///
/// # Safety
/// As `body_general_step`.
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
    unsafe { stepped(context, |cx| owner_record_step(cx, call_pc)) }
}

/// `lane_body_step` for a row the planner packed (`LaneHelper::StepPacked`, `CallRow::HelperPacked`): its family
/// runs the instruction the planner decoded, `first` and `imm` (`family_helpers::direct`), where it can; else the
/// general step, which decodes the record at `call_pc` as `lane_body_step` does.
///
/// # Safety
/// As `lane_body_step`, and `first` and `imm` are the packed words of the record at `call_pc`.
// HAND-WRITTEN [lane handler]
// Why: tries the direct run of a packed instruction, then falls back to the body step, choosing the path by hand.
// Delete by: route the packed instruction through the staged step on its row, so this direct-then-general split goes away.
pub(crate) unsafe extern "C" fn lane_body_step_packed(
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
// HAND-WRITTEN [lane handler]
// Why: guards a missing context and hands an allocation to the allocate handler, deciding its tier by hand.
// Delete by: route the Allocate row through tier_model::pick, so the lane runs the staged row, not a hand handler.
pub(crate) unsafe extern "C" fn lane_allocate_step(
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
    unsafe { stepped(context, |cx| lane_allocate_in(cx, call_pc)) }
}

/// `lane_allocate_step` with the context of the running body (`native_frames::in_innermost_frame`).
///
/// # Safety
/// As `lane_allocate_step`.
// HAND-WRITTEN [lane handler]
// Why: decodes the Allocate row with its own proof and builds the allocation from the lane registers by hand.
// Delete by: decode the row with Operation decode from the instruction instead of building it; the proof lives on the row.
unsafe fn lane_allocate_in(cx: *mut LaneContext, call_pc: u64) -> u64 {
    use crate::compiled::{LANE_CALL_COMPLETED, LANE_CALL_MISSED};
    let r = unsafe { (*cx).registers };
    let body = running_body_in_lane(cx);
    let instruction = body.widened(body.code[call_pc as usize]);
    let Some((destination, allocation)) =
        quench_runtime::staged::Allocation::decode(instruction, &[])
    else {
        return LANE_CALL_MISSED;
    };
    let Some(value) = (unsafe { super::lane_frame::lane_allocation(cx.cast(), r, allocation) })
    else {
        return LANE_CALL_MISSED;
    };
    // SAFETY: the allocation ran no guest code, so the lane's register file is `r`'s still.
    unsafe { (*cx).registers }.set(destination, value);
    LANE_CALL_COMPLETED
}

/// The `JumpBinaryFalse` record at `call_pc` of the running body where `comparison_decision` decides it over its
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
// HAND-WRITTEN [Meaning CompareJump]
// Why: checks that the call record is a CompareJump and decides a comparison branch from its record at the call site.
// Delete by: a staged row query on the CompareJump row replaces this meaning check, and the leaf case moves to an edge fact.
pub(crate) unsafe fn decided_compare_jump(cx: *mut LaneContext, call_pc: u64) -> Option<u64> {
    use crate::compiled::{LANE_CALL_BRANCHED, LANE_CALL_COMPLETED};
    // A body entered as a frameless leaf (`enter_cell_body_in_lane`) runs before its activation is made: the
    // running function is still its caller's, whose record at `call_pc` is another instruction
    // (typescript-lib's `(e,t)=>processRootFile(...)` skipped its `LoadCapture` as its caller's comparison).
    // The general step materializes the leaf first.
    // SAFETY: the running lane's context.
    if !unsafe { (*cx).leaf.call }.is_null() {
        return None;
    }
    // SAFETY: the context's program outlives the lane run.
    let body = running_body_in_lane(cx);
    let instruction = body.widened(*body.code.get(call_pc as usize)?);
    if !quench_runtime::staged::meaning::means(
        instruction,
        quench_runtime::staged::meaning::Meaning::CompareJump,
    ) || instruction.result_flags() != 0
    {
        return None;
    }
    let stack = &unsafe { vm(cx) }.lane_stack;
    let r = if stack.top_is_native() || stack.top_native().is_some() {
        let local = |encoded: u16| {
            quench_runtime::bytecode::Operand(encoded).kind()
                == Some(quench_runtime::bytecode::OperandKind::Local)
        };
        if local(instruction.operand_b().0) || local(instruction.operand_c().0) {
            return None;
        }
        Registers(stack.top_frame()?.window_ptr())
    } else {
        unsafe { (*cx).registers }
    };
    let (left, right) = (
        operand_value_in_lane(cx, r, instruction.operand_b().0)?,
        operand_value_in_lane(cx, r, instruction.operand_c().0)?,
    );
    let holds = comparison_decision(
        unsafe { vm(cx) },
        instruction.binary_operator_field(),
        left,
        right,
    )?;
    Some(if holds {
        LANE_CALL_COMPLETED
    } else {
        LANE_CALL_BRANCHED
    })
}
