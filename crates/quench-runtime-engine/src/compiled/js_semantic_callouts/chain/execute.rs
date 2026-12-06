//! The execution of one instruction of a semantic callout's chain: its captured value, its call's
//! in-loop transition or its semantic operation, and the diagnostics of the call it makes.

use super::*;

/// Executes the instruction at `pc` once. Where its call is sampled by the JIT diagnostics, the call's
/// target and duration are recorded with its outcome. `Err` is the callout's own error; `Ok` is the
/// instruction's step.
pub(super) fn execute_instruction<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    pc: usize,
    instruction: WideInstruction,
    next: &mut usize,
    frame_function: u32,
) -> Result<Result<StepResult, JsError>, JsError> {
    let is_call = meaning_compiled::is_ordinary_call(instruction);
    if !(is_call && site.vm.program_state.programs.js_jit_diagnostics_enabled()) {
        return Ok(run_instruction::<SINGLE_OPERATION>(
            site,
            operation,
            instruction,
            next,
            is_call,
        )?
        .0);
    }
    let target = direct_call_target(site, instruction);
    let started = call_sample_start(site, pc, instruction);
    let (step, pushed) =
        run_instruction::<SINGLE_OPERATION>(site, operation, instruction, next, is_call)?;
    let outcome = call_outcome(&step, pushed);
    site.vm.program_state.programs.record_js_jit_call_site(
        site.dispatch.program_id,
        frame_function,
        pc,
        instruction.op(),
        target,
        outcome,
        started.map(|started| u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)),
    );
    Ok(step)
}

/// The user function a call in the frame calls directly (its program and function), if it is one.
fn direct_call_target(site: &Site<'_>, instruction: WideInstruction) -> Option<(u32, u32)> {
    site.vm.call_stack.frames[site.dispatch.frame]
        .registers
        .get(usize::from(instruction.register_b()))
        .copied()
        .and_then(|callee| site.vm.function_record(callee))
        .and_then(|record| match &record.kind {
            quench_runtime::tier_surface::FunctionKind::User(program, function) => {
                Some((program.raw(), *function))
            }
            _ => None,
        })
}

/// The start of a call at `pc` that the JIT diagnostics sample, else `None`.
fn call_sample_start(
    site: &Site<'_>,
    pc: usize,
    instruction: WideInstruction,
) -> Option<std::time::Instant> {
    site.vm
        .programs
        .should_sample_js_jit_call_site(
            site.dispatch.program_id,
            site.vm.call_stack.frames[site.dispatch.frame].function,
            pc,
            instruction.op(),
        )
        .then(std::time::Instant::now)
}

fn run_instruction<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    instruction: WideInstruction,
    next: &mut usize,
    is_call: bool,
) -> Result<(Result<StepResult, JsError>, bool), JsError> {
    let capture = captured_value(site, instruction);
    let call = in_loop_call(site, instruction, *next, is_call);
    // A pushed call is the shared frame transition however it then completes.
    let pushed = matches!(call, Some(Ok(StepResult::PushFrame { .. })));
    let in_loop = call.map(|step| {
        site.vm
            .complete_pushed_call(site.program, site.dispatch.frame, instruction, step)
    });
    let step = if let Some(value) = capture {
        write_capture(site, instruction, value)?;
        Ok(StepResult::Continue)
    } else if let Some(step) = in_loop {
        step
    } else {
        operation_step::<SINGLE_OPERATION>(site, operation, instruction, next)
    };
    Ok((completed_construction(site, instruction, step), pushed))
}

/// The value a load of a capture reads, where `instruction` is one.
fn captured_value(
    site: &mut Site<'_>,
    instruction: WideInstruction,
) -> Option<quench_runtime::Value> {
    if !matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(instruction),
        Some(quench_runtime::staged::Operation::LoadCapture { .. })
    ) {
        return None;
    }
    site.vm.cached_direct_capture(
        site.dispatch.frame,
        instruction.capture_depth(),
        instruction.capture_slot(),
    )
}

/// Writes a captured `value` to the capture load's result register.
fn write_capture(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    value: quench_runtime::Value,
) -> Result<(), JsError> {
    let destination = site.vm.call_stack.frames[site.dispatch.frame]
        .registers
        .get_mut(usize::from(instruction.result_register()))
        .ok_or_else(|| {
            JsError::validation("native JS capture result register is invalid".into())
        })?;
    *destination = value;
    Ok(())
}

/// The in-loop transition of the call `instruction` at `next`, before its completion, where the
/// call may take one (`Static AOT helpers and JIT dispatch offer the same guarded frame transition
/// before falling back to the call's semantic operation`).
fn in_loop_call(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    next: usize,
    is_call: bool,
) -> Option<Result<StepResult, JsError>> {
    if site.dispatch.allow_inline_calls && is_call {
        site.vm
            .try_inline_user_call(site.program, site.dispatch.frame, instruction, next)
    } else {
        None
    }
}

/// The step of the instruction's semantic operation: the entry's resolved operation, or the one its
/// opcode names.
fn operation_step<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    instruction: WideInstruction,
    next: &mut usize,
) -> Result<StepResult, JsError> {
    if SINGLE_OPERATION {
        (operation.expect("validated semantic operation").execute)(
            site.vm,
            site.program,
            site.dispatch.frame,
            instruction,
            next,
            site.dispatch.allow_inline_calls,
        )
    } else {
        (Vm::resolve_step_operation(instruction.op()))(
            site.vm,
            site.program,
            site.dispatch.frame,
            instruction,
            next,
            site.dispatch.allow_inline_calls,
        )
    }
}

/// A construction the operation pushed completes as a pushed call does.
fn completed_construction(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    step: Result<StepResult, JsError>,
) -> Result<StepResult, JsError> {
    if meaning_compiled::is_construct(instruction) && site.dispatch.allow_inline_calls {
        site.vm
            .complete_pushed_call(site.program, site.dispatch.frame, instruction, step)
    } else {
        step
    }
}

/// The JIT diagnostics' outcome of a call whose step is `step`, `pushed` where the call pushed a frame.
fn call_outcome(
    step: &Result<StepResult, JsError>,
    pushed: bool,
) -> quench_runtime::vm::program_store::JsJitCallOutcome {
    use quench_runtime::vm::program_store::JsJitCallOutcome as Outcome;
    use quench_runtime::vm::{StepResult, Suspended};
    match step {
        _ if pushed => Outcome::PushFrame,
        Ok(StepResult::Continue) => Outcome::Continue,
        Ok(StepResult::TailCall) => Outcome::TailCall,
        Ok(StepResult::PushFrame { .. } | StepResult::ResumeFrames(_)) => Outcome::PushFrame,
        Ok(StepResult::Return(_)) => Outcome::Return,
        Ok(StepResult::Suspend(Suspended::Await { .. })) => Outcome::Await,
        Ok(StepResult::Suspend(Suspended::Yield { .. })) => Outcome::Yield,
        Err(_) => Outcome::Error,
    }
}
