//! The step chain of a JavaScript semantic callout: the instruction its entry names, or for a
//! dynamic entry the run of instructions it falls through, executed in the shared VM with the
//! exact continuations the callout reports.

use super::*;

/// The activation a callout runs in: the VM, the dispatch payload it was entered with, the residual
/// program and the function body that payload names.
struct Site<'a> {
    vm: &'a mut Vm,
    dispatch: &'a mut JsStepDispatch,
    program: &'a ResidualProgram,
    body: &'a Function,
}

/// The frame a chain started in: the VM's frame count and the function of its frame. A chain stops
/// where either changes.
#[derive(Clone, Copy)]
struct ChainEntry {
    depth: usize,
    function: u32,
}

/// What follows an instruction that continued: the callout's step, or the next link of the chain.
enum Chain {
    Done(JsCalloutStep),
    Next {
        pc: usize,
        instruction: WideInstruction,
        next: usize,
    },
}

/// Runs the callout at PC `function` of the activation `context`: its entry's instruction and the
/// chain it falls through. `entered_from` records the program the activation switched away from.
///
/// # Safety
/// As `js_semantic_callout`: `context` is live for this call, and `arguments` is null or a live
/// `NativeJsOperands` matching the instruction at `function`.
pub(super) unsafe fn run_callout<const SINGLE_OPERATION: bool>(
    operation: Option<&StaticJsOperation>,
    context: &CallContext,
    function: u64,
    arguments: *const u64,
    entered_from: &std::cell::Cell<Option<ProgramId>>,
) -> Result<JsCalloutStep, JsError> {
    let pc = usize::try_from(function)
        .map_err(|_| JsError::validation("native JS PC does not fit usize".into()))?;
    // SAFETY: the owning activation (`JsStepDispatch::with`) keeps the payload and VM live through the callout.
    let dispatch = unsafe { &mut *context.adapter_payload.cast::<JsStepDispatch>() };
    // SAFETY: as above; the context's VM outlives the callout.
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    if vm.active_program != dispatch.program_id {
        entered_from.set(Some(vm.active_program));
        vm.set_active_program(dispatch.program_id);
    }
    // SAFETY: the owning activation (`JsStepDispatch::with`) admits both pointers once and retains the shared
    // program until native execution (including reentry) finishes; release needs it unique.
    let program = unsafe { &*(dispatch.residual as *const ResidualProgram) };
    let body = unsafe { &*dispatch.body };
    let mut site = Site {
        vm,
        dispatch,
        program,
        body,
    };
    if SINGLE_OPERATION && site.dispatch.stop_pc == pc {
        let frame = &mut site.vm.frames[site.dispatch.frame];
        frame.pc = pc;
        frame.pc_is_resume = true;
        return Ok(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc: pc,
            result: Ok(StepResult::Continue),
        }));
    }
    let packed = *body
        .code
        .get(pc)
        .ok_or_else(|| JsError::validation("native JS PC is outside function".into()))?;
    let instruction = if SINGLE_OPERATION {
        // SAFETY: the caller's contract makes `arguments` the entry's linked operands.
        unsafe { semantic_instruction(&site, operation, arguments, pc, packed)? }
    } else {
        body.widened(packed)
    };
    let next_pc = pc
        .checked_add(1)
        .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;
    // Entry admits these homes, and every effectful continuation validates
    // them before native code resumes. No frame-storage mutation occurs
    // between that edge and this callout; polling here duplicates its proof.
    let frame = &mut site.vm.frames[site.dispatch.frame];
    frame.pc = pc;
    frame.pc_is_resume = false;
    if let Err(error) = site.vm.check_execution_interrupt() {
        return Ok(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc,
            result: Err(error),
        }));
    }
    if !SINGLE_OPERATION && let Some(step) = cached_field_read(&mut site, instruction, pc, next_pc)?
    {
        return Ok(step);
    }
    if !SINGLE_OPERATION && let Some(step) = cached_field_store(&mut site, instruction, next_pc) {
        return Ok(step);
    }
    let entry = ChainEntry {
        depth: site.vm.frames.len(),
        function: site.vm.frames[site.dispatch.frame].function,
    };
    run_chain::<SINGLE_OPERATION>(&mut site, operation, (pc, instruction, next_pc), entry)
}

/// The instruction a semantic entry runs: the linked operands of its `operation`, whose opcode must be
/// the opcode of the instruction at `pc` (`packed`).
///
/// # Safety
/// `arguments` is a live `NativeJsOperands` of this compiler build, or null.
unsafe fn semantic_instruction(
    site: &Site<'_>,
    operation: Option<&StaticJsOperation>,
    arguments: *const u64,
    pc: usize,
    packed: quench_runtime::bytecode::Instr,
) -> Result<WideInstruction, JsError> {
    let selected =
        operation.ok_or_else(|| JsError::validation("invalid native semantic opcode".into()))?;
    // Linked operands are already resolved. Admission needs only the
    // source opcode, not a second decoding of every operand field.
    let source_opcode = site.body.op_of(packed);
    if selected.opcode != source_opcode {
        return Err(JsError::validation(
            "native semantic opcode does not match instruction".into(),
        ));
    }
    if arguments.is_null() {
        return Err(JsError::validation(
            "native semantic operands are missing".into(),
        ));
    }
    #[cfg(feature = "profile-native-ops")]
    {
        let source_instruction = site.body.widened(packed);
        quench_runtime::vm::native_op_profile::record_site(
            site.dispatch.program_id.raw(),
            site.vm.frames[site.dispatch.frame].function,
            pc,
            source_instruction,
            site.body
                .name
                .or(site.body.inferred_name)
                .and_then(|atom| site.program.atoms.get(atom as usize)),
            || native_operation_fallback_kind(site.vm, site.dispatch.frame, source_instruction),
        );
    }
    // SAFETY: linked code supplies resolved operands under the entry's
    // ABI contract; the source opcode check precedes all guest effects.
    Ok(
        unsafe { &*arguments.cast::<quench_runtime::vm::native_operands::NativeJsOperands>() }
            .instruction(selected.opcode),
    )
}

/// A field read the cache already holds answers its instruction: the value goes to its result
/// register, or is returned from the frame. `None` leaves the instruction to its step.
fn cached_field_read(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    pc: usize,
    next_pc: usize,
) -> Result<Option<JsCalloutStep>, JsError> {
    if !(quench_runtime::staged::Operation::<u64, ()>::is_field_read(instruction)
        && (instruction.result_flags() == 0
            || instruction.result_flags() == quench_runtime::bytecode::RETURN_REGISTER)
        && !instruction.writes_current_this()
        && (instruction.returns_from_frame() || next_pc < site.body.code.len()))
    {
        return Ok(None);
    }
    let Some(FieldLookup::Atom {
        base, cache_site, ..
    }) = instruction.field_lookup()
    else {
        return Ok(None);
    };
    let Some(receiver_register) = base.register_index() else {
        return Ok(None);
    };
    let Some(receiver) = site.vm.frames[site.dispatch.frame]
        .registers
        .get(usize::from(receiver_register))
        .copied()
    else {
        return Ok(None);
    };
    let probe = site.vm.cached_field_hit(site.program, receiver, cache_site);
    if site.vm.programs.js_jit_diagnostics_enabled() {
        site.vm.programs.record_js_jit_field_cache_probe(
            site.dispatch.program_id,
            site.vm.frames[site.dispatch.frame].function,
            cache_site,
            matches!(&probe, quench_runtime::vm::object::FieldCacheProbe::Hit(_)),
        );
    }
    let quench_runtime::vm::object::FieldCacheProbe::Hit(value) = probe else {
        return Ok(None);
    };
    let frame = &mut site.vm.frames[site.dispatch.frame];
    if instruction.returns_from_frame() {
        frame.pc = pc;
        frame.pc_is_resume = false;
        return Ok(Some(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc,
            result: Ok(quench_runtime::vm::StepResult::Return(value)),
        })));
    }
    let destination = frame
        .registers
        .get_mut(usize::from(instruction.result_register()))
        .ok_or_else(|| JsError::validation("native JS field result register is invalid".into()))?;
    *destination = value;
    frame.pc = next_pc;
    frame.pc_is_resume = true;
    Ok(Some(JsCalloutStep::Continue(next_pc)))
}

/// A named field store through a register receiver that the cache already holds completes its
/// instruction: the frame moves on to `next_pc`. `None` leaves the instruction to its step.
fn cached_field_store(
    site: &mut Site<'_>,
    instruction: WideInstruction,
    next_pc: usize,
) -> Option<JsCalloutStep> {
    if !(matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(instruction),
        Some(quench_runtime::staged::Operation::SetField { base: Some(_), .. })
    ) && instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && next_pc < site.body.code.len())
    {
        return None;
    }
    let frame = &site.vm.frames[site.dispatch.frame];
    let (Some(receiver), Some(value)) = (
        frame
            .registers
            .get(usize::from(instruction.register_b()))
            .copied(),
        frame
            .registers
            .get(usize::from(instruction.register_a()))
            .copied(),
    ) else {
        return None;
    };
    let hit = site.vm.cached_field_store_hit(
        site.program,
        receiver,
        instruction.atom_index(),
        value,
        instruction.cache_site_index(),
    );
    if site.vm.programs.js_jit_diagnostics_enabled() {
        site.vm.programs.record_js_jit_field_store_cache_probe(
            site.dispatch.program_id,
            site.vm.frames[site.dispatch.frame].function,
            hit,
        );
    }
    if !hit {
        return None;
    }
    let frame = &mut site.vm.frames[site.dispatch.frame];
    frame.pc = next_pc;
    frame.pc_is_resume = true;
    Some(JsCalloutStep::Continue(next_pc))
}

/// Runs the chain from `start` (the instruction at its PC, and its next PC): each instruction's step
/// while it continues at its fallthrough, and the step that stops the callout.
fn run_chain<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    start: (usize, WideInstruction, usize),
    entry: ChainEntry,
) -> Result<JsCalloutStep, JsError> {
    let (mut pc, mut instruction, mut next) = start;
    loop {
        let layout = instruction.op().control_flow_layout();
        match execute_instruction::<SINGLE_OPERATION>(
            site,
            operation,
            pc,
            instruction,
            &mut next,
            entry.function,
        )? {
            Ok(StepResult::Continue) => {
                match advance_chain::<SINGLE_OPERATION>(site, pc, layout, next, entry)? {
                    Chain::Done(step) => return Ok(step),
                    Chain::Next {
                        pc: following,
                        instruction: following_instruction,
                        next: following_next,
                    } => {
                        (pc, instruction, next) = (following, following_instruction, following_next)
                    }
                }
            }
            result => {
                return Ok(JsCalloutStep::Stop(JsNativeStep {
                    instruction_pc: pc,
                    next_pc: next,
                    result,
                }));
            }
        }
    }
}

/// What follows a `Continue` at `pc` with next PC `next`: the callout's own step where the chain
/// stops, else the instruction at `next` as the chain's next link. `Err` is the callout's own error.
fn advance_chain<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    pc: usize,
    layout: ControlFlowLayout,
    next: usize,
    entry: ChainEntry,
) -> Result<Chain, JsError> {
    if next >= site.body.code.len() {
        let frame = &mut site.vm.frames[site.dispatch.frame];
        frame.pc = pc;
        frame.pc_is_resume = false;
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc: next,
            result: Err(JsError::validation(
                "native JS continuation is outside its function".into(),
            )),
        })));
    }
    let frame = &mut site.vm.frames[site.dispatch.frame];
    frame.pc = next;
    frame.pc_is_resume = true;
    if !js_native_frame_storage_unchanged(frame, site.dispatch) {
        // The operation ran once. Return the transition to the frame owner at its already-computed successor.
        frame.js_jit_skip_entry_once = next == 0;
        site.vm.active_registers = frame.registers.as_mut_ptr();
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc: next,
            result: Ok(StepResult::Continue),
        })));
    }
    if site.vm.frames.len() != entry.depth
        || site.vm.frames[site.dispatch.frame].function != entry.function
    {
        // Do not carry a native continuation across a call or
        // return that changed the active VM frame.
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: pc,
            next_pc: next,
            result: Ok(StepResult::Continue),
        })));
    }
    let fallthrough = layout == ControlFlowLayout::Fallthrough && next == pc.saturating_add(1);
    if SINGLE_OPERATION || !fallthrough {
        // Only generated code consumes these raw views. A stopped
        // dispatch discards them, and a batched VM operation will
        // refresh once at the boundary before native execution.
        site.dispatch.refresh_heap_bases(site.vm, site.program);
        return Ok(Chain::Done(JsCalloutStep::Continue(next)));
    }
    let Some(packed) = site.body.code.get(next).copied() else {
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: next,
            next_pc: next,
            result: Err(JsError::validation(
                "native JS continuation is outside function".into(),
            )),
        })));
    };
    let instruction = site.body.widened(packed);
    let following = next
        .checked_add(1)
        .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;
    let frame = &mut site.vm.frames[site.dispatch.frame];
    frame.pc = next;
    frame.pc_is_resume = false;
    if let Err(error) = site.vm.check_execution_interrupt() {
        return Ok(Chain::Done(JsCalloutStep::Stop(JsNativeStep {
            instruction_pc: next,
            next_pc: following,
            result: Err(error),
        })));
    }
    Ok(Chain::Next {
        pc: next,
        instruction,
        next: following,
    })
}

/// Executes the instruction at `pc` once. Where its call is sampled by the JIT diagnostics, the call's
/// target and duration are recorded with its outcome. `Err` is the callout's own error; `Ok` is the
/// instruction's step.
fn execute_instruction<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    pc: usize,
    instruction: WideInstruction,
    next: &mut usize,
    frame_function: u32,
) -> Result<Result<StepResult, JsError>, JsError> {
    let is_call = meaning_compiled::is_ordinary_call(instruction);
    if !(is_call && site.vm.programs.js_jit_diagnostics_enabled()) {
        return Ok(run_instruction::<SINGLE_OPERATION>(
            site,
            operation,
            instruction,
            next,
            is_call,
        )?
        .0);
    }
    let target = site.vm.frames[site.dispatch.frame]
        .registers
        .get(usize::from(instruction.register_b()))
        .copied()
        .and_then(|callee| site.vm.function_record(callee))
        .and_then(|record| match &record.kind {
            quench_runtime::tier_surface::FunctionKind::User(program, function) => {
                Some((program.raw(), *function))
            }
            _ => None,
        });
    let started = site
        .vm
        .programs
        .should_sample_js_jit_call_site(
            site.dispatch.program_id,
            site.vm.frames[site.dispatch.frame].function,
            pc,
            instruction.op(),
        )
        .then(std::time::Instant::now);
    let (step, pushed) =
        run_instruction::<SINGLE_OPERATION>(site, operation, instruction, next, is_call)?;
    let outcome = call_outcome(&step, pushed);
    site.vm.programs.record_js_jit_call_site(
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

/// Runs the instruction once: its captured value, its call's in-loop transition or its step operation,
/// completed as a pushed call or a construction. Also reports whether the call pushed a frame. `Err`
/// is the callout's own error.
fn run_instruction<const SINGLE_OPERATION: bool>(
    site: &mut Site<'_>,
    operation: Option<&StaticJsOperation>,
    instruction: WideInstruction,
    next: &mut usize,
    is_call: bool,
) -> Result<(Result<StepResult, JsError>, bool), JsError> {
    let capture = if matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(instruction),
        Some(quench_runtime::staged::Operation::LoadCapture { .. })
    ) {
        site.vm.cached_direct_capture(
            site.dispatch.frame,
            instruction.capture_depth(),
            instruction.capture_slot(),
        )
    } else {
        None
    };
    // Static AOT helpers and JIT dispatch offer the same guarded frame
    // transition before falling back to the call's semantic operation.
    let in_loop_call = if site.dispatch.allow_inline_calls && is_call {
        site.vm
            .try_inline_user_call(site.program, site.dispatch.frame, instruction, *next)
    } else {
        None
    };
    // A pushed call is the shared frame transition however it then completes.
    let pushed = matches!(in_loop_call, Some(Ok(StepResult::PushFrame { .. })));
    let in_loop_call = in_loop_call.map(|step| {
        site.vm
            .complete_pushed_call(site.program, site.dispatch.frame, instruction, step)
    });
    let step = if let Some(value) = capture {
        let destination = site.vm.frames[site.dispatch.frame]
            .registers
            .get_mut(usize::from(instruction.result_register()))
            .ok_or_else(|| {
                JsError::validation("native JS capture result register is invalid".into())
            })?;
        *destination = value;
        Ok(StepResult::Continue)
    } else if let Some(step) = in_loop_call {
        step
    } else if SINGLE_OPERATION {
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
    };
    // A construction the operation pushed completes as a pushed call does.
    let step = if meaning_compiled::is_construct(instruction) && site.dispatch.allow_inline_calls {
        site.vm
            .complete_pushed_call(site.program, site.dispatch.frame, instruction, step)
    } else {
        step
    };
    Ok((step, pushed))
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
