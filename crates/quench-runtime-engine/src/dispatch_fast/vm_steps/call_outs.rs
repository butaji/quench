//! The call-out steps of a lane body (`vm_operation_step`): the record's operation, its operands read from the
//! running registers, and the status or the resume the body is left with after the step.
use super::*;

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
) -> (
    quench_runtime::staged::CallOut,
    Option<quench_runtime::bytecode::Register>,
) {
    quench_runtime::staged::Operation::<(), ()>::decode(
        instruction,
        quench_runtime::staged::DecodeContext::of(code),
    )
    .and_then(|row| row.general_call_out())
    .unwrap_or_else(|| panic!("a call-out record decodes: {:?}", instruction.op()))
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
