//! The call-out steps of a lane body (`vm_operation_step`): the record's operation, its operands read from the
//! running registers, and the status or the resume the body is left with after the step.
use super::*;

/// The call-out of the record at `call_pc`, its operands read from the running registers:
/// `LANE_CALL_COMPLETED` with the result written to its register, `LANE_CALL_MISSED` where it
/// raised (the error stashed for the general path, which re-runs the record and raises it), or
/// `LANE_CALL_LEFT` where guest code it ran made the lane's activations frames, which leave the
/// body at the next record. A decision (`NumericFrame::general_decision`) completes with `LANE_CALL_HOLDS` where
/// the comparison held.
#[unsafe(export_name = "quench_lane_vm_operation_step")]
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
    // SAFETY: the caller's contract.
    crate::dispatch_fast::helper_return::complete(context, call_pc, || unsafe {
        stepped(context, |cx| vm_operation_step_in(cx, call_pc))
    })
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
    let Some(edge) = in_place_in_lane(cx, ip, |vm, code| {
        vm.call_out_row(
            code,
            (function, call_pc as usize + 1),
            instruction,
            LaneRegisters(cx),
        )
    }) else {
        return raised_step_status(cx, r, ip);
    };
    let holds = edge == Some(quench_runtime::staged::Edge::Following);
    // Guest code the step ran may have made the activations frames, whose registers these are.
    let after = unsafe { (*cx).registers };
    if after.0 != r.0 {
        let resume = unsafe { call_out_resume((*cx).base, ip, instruction, edge) };
        let result = host_destination(code, instruction);
        return left_at(
            cx,
            resume,
            result.map_or(Value::UNDEFINED, |register| after.get(register)),
        );
    }
    if holds {
        crate::compiled::LANE_CALL_HOLDS
    } else {
        crate::compiled::LANE_CALL_COMPLETED
    }
}

/// The register the call-out of `instruction` defines, if any: its host step's (`Operation::host_step`), else
/// the instruction's result register (`defined_register`), as a generic `Binary`'s, whose `+` may run guest code.
fn host_destination(
    code: &quench_runtime::bytecode::ResidualProgram,
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::Register> {
    quench_runtime::staged::Operation::<(), ()>::decode(
        instruction,
        quench_runtime::staged::DecodeContext::of(code),
    )
    .expect("a call-out record decodes")
    .host_step()
    .map_or_else(|| instruction.defined_register(), |step| step.destination)
}

/// The instruction a call-out that left the body resumes at: a decision that failed took its jump
/// (`JumpBinaryFalse`, the row's `Edge::Target`), every other call-out the record after `ip`.
///
/// # Safety
/// `base` is the running body's first record, and the jump target is a record of it.
unsafe fn call_out_resume(
    base: Ip,
    ip: Ip,
    instruction: WideInstruction,
    edge: Option<quench_runtime::staged::Edge>,
) -> Ip {
    match edge {
        Some(quench_runtime::staged::Edge::Target) => unsafe {
            base.add(instruction.jump_target() as usize)
        },
        _ => following(ip),
    }
}
