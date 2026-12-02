//! JavaScript semantic callouts: the native entry a compiled JS body calls for an operation it
//! does not lower, and the step loop that runs it in the shared VM.

use super::*;

pub(crate) fn native_js_start_pc(
    builder: &mut FunctionBuilder<'_>,
    context: ir::Value,
) -> ir::Value {
    use quench_runtime::staged::machine::Lane;
    let pointer = emit_machine::of_in_lane(builder.func.signature.params[0].value_type);
    let mut stage = object_slots::emit(builder);
    let payload = stage.raw_load(
        pointer,
        MemFlagsData::trusted(),
        context,
        std::mem::offset_of!(CallContext, head.adapter_payload) as i32,
    );
    stage.raw_load(
        Lane::I64,
        MemFlagsData::trusted(),
        payload,
        std::mem::offset_of!(JsStepDispatch, start_pc) as i32,
    )
}

/// Execute one compile-time-selected semantic operation and return its exact
/// continuation. This entry never batches subsequent bytecodes.
///
/// # Safety
/// `context` must be a live shared native-entry context for `H`, with its
/// frame, program and adapter payload rooted through this call. `result` must
/// point to a writable result word. `arguments` must point to an aligned,
/// live `NativeJsOperands` from this compiler build, matching the instruction
/// at the supplied PC. Operand structure is resolved before native execution.
#[cfg(feature = "native-execution")]
pub unsafe extern "C" fn native_js_operation_entry<const OPCODE: usize>(
    context: *mut std::ffi::c_void,
    pc: u64,
    arguments: *const u64,
    result: *mut u64,
) -> i64 {
    #[cfg(feature = "profile-native-ops")]
    quench_runtime::vm::native_op_profile::record(OPCODE);
    // SAFETY: forwarded from this entry's native ABI contract. Invalid opcode
    // constants are reported inside the shared exception boundary.
    unsafe { js_semantic_callout::<true, OPCODE>(context.cast(), pc, arguments, result) }
}

/// Whether the callout's step pushed a frame: it runs in the program its push made active, so
/// the program that was running when the code was entered is not made active again over it.
#[cfg(feature = "native-execution")]
pub(super) fn pushed_a_frame<E>(called: &Result<Result<JsCalloutStep, JsError>, E>) -> bool {
    matches!(
        called,
        Ok(Ok(JsCalloutStep::Stop(JsNativeStep {
            result: Ok(StepResult::PushFrame { .. } | StepResult::ResumeFrames(_)),
            ..
        })))
    )
}

#[cfg(feature = "native-execution")]
pub(super) unsafe fn js_semantic_callout<const SINGLE_OPERATION: bool, const OPCODE: usize>(
    context: *mut CallContext,
    function: u64,
    arguments: *const u64,
    result: *mut u64,
) -> i64 {
    // The opcode resolves its operation statically; the boundary around the step is the same for
    // every opcode, so one body per host runs it (`js_semantic_callout_with`): one copy per opcode was
    // 290 instances of ~6 KB that every edit to a helper it inlines compiled again.
    let operation = const {
        if SINGLE_OPERATION {
            match Op::from_index(OPCODE) {
                Some(opcode) => Some(StaticJsOperation {
                    opcode,
                    execute: Vm::resolve_step_operation(opcode),
                }),
                None => None,
            }
        } else {
            None
        }
    };
    // SAFETY: forwarded from this callout's contract.
    unsafe {
        js_semantic_callout_with::<SINGLE_OPERATION>(
            operation, context, function, arguments, result,
        )
    }
}

/// `js_semantic_callout`'s body, with the operation its opcode resolved (`None` for the dynamic entry).
#[cfg(feature = "native-execution")]
#[inline(never)]
// HAND-WRITTEN [Operation LoadCapture; Operation SetField]
// Why: resolves the LoadCapture and SetField operations by hand inside the callout before running the native code.
// Delete by: the callout should run the staged decode of its row, with the operation supplied by the row rather than matched here.
pub unsafe fn js_semantic_callout_with<const SINGLE_OPERATION: bool>(
    operation: Option<StaticJsOperation>,
    context: *mut CallContext,
    function: u64,
    arguments: *const u64,
    result: *mut u64,
) -> i64 {
    // The shared trampoline marks its active context while native code runs.
    // Clear it while Rust semantics and any host or guest helper run, so a
    // fault there is never mistaken for a generated-code fault.
    let active = ACTIVE_CONTEXT.with(|current| current.replace(std::ptr::null_mut()));
    // SAFETY: the compiled entry's owner keeps this context and adapter payload
    // alive through the callout.
    let context_ref = unsafe { &mut *context };
    // The program whose code called (a function of another program than the one running makes
    // its constants the active ones for the step), restored after it.
    let entered_from = std::cell::Cell::new(None);
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let pc = usize::try_from(function)
            .map_err(|_| JsError::validation("native JS PC does not fit usize".into()))?;
        let dispatch = unsafe { &mut *context_ref.adapter_payload.cast::<JsStepDispatch>() };
        let vm = unsafe { &mut *context_ref.vm.cast::<Vm>() };
        if vm.active_program != dispatch.program_id {
            entered_from.set(Some(vm.active_program));
            vm.set_active_program(dispatch.program_id);
        }
        // SAFETY: the owning activation (`JsStepDispatch::with`) admits both pointers once and retains the shared
        // program until native execution (including reentry) finishes; release needs it unique.
        let program = unsafe { &*(dispatch.residual as *const ResidualProgram) };
        let body = unsafe { &*dispatch.body };
        #[cfg(feature = "native-execution")]
        if SINGLE_OPERATION && dispatch.stop_pc == pc {
            let frame = &mut vm.frames[dispatch.frame];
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
            let selected = operation
                .as_ref()
                .ok_or_else(|| JsError::validation("invalid native semantic opcode".into()))?;
            // Linked operands are already resolved. Admission needs only the
            // source opcode, not a second decoding of every operand field.
            let source_opcode = body.op_of(packed);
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
                let source_instruction = body.widened(packed);
                quench_runtime::vm::native_op_profile::record_site(
                    dispatch.program_id.raw(),
                    vm.frames[dispatch.frame].function,
                    pc,
                    source_instruction,
                    body.name
                        .or(body.inferred_name)
                        .and_then(|atom| program.atoms.get(atom as usize)),
                    || native_operation_fallback_kind(vm, dispatch.frame, source_instruction),
                );
            }
            // SAFETY: linked code supplies resolved operands under the entry's
            // ABI contract; the source opcode check precedes all guest effects.
            unsafe { &*arguments.cast::<quench_runtime::vm::native_operands::NativeJsOperands>() }
                .instruction(selected.opcode)
        } else {
            body.widened(packed)
        };
        let next_pc = pc
            .checked_add(1)
            .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;

        let frame = &mut vm.frames[dispatch.frame];
        // Entry admits these homes, and every effectful continuation validates
        // them before native code resumes. No frame-storage mutation occurs
        // between that edge and this callout; polling here duplicates its proof.
        frame.pc = pc;
        frame.pc_is_resume = false;
        if let Err(error) = vm.check_execution_interrupt() {
            return Ok(JsCalloutStep::Stop(JsNativeStep {
                instruction_pc: pc,
                next_pc,
                result: Err(error),
            }));
        }

        if !SINGLE_OPERATION
            && quench_runtime::staged::Operation::<u64, ()>::is_field_read(instruction)
            && (instruction.result_flags() == 0
                || instruction.result_flags() == quench_runtime::bytecode::RETURN_REGISTER)
            && !instruction.writes_current_this()
            && (instruction.returns_from_frame() || next_pc < body.code.len())
            && let Some(FieldLookup::Atom {
                base, cache_site, ..
            }) = instruction.field_lookup()
            && let Some(receiver_register) = base.register_index()
            && let Some(receiver) = vm.frames[dispatch.frame]
                .registers
                .get(usize::from(receiver_register))
                .copied()
        {
            let probe = vm.cached_field_hit(program, receiver, cache_site);
            if vm.programs.js_jit_diagnostics_enabled() {
                vm.programs.record_js_jit_field_cache_probe(
                    dispatch.program_id,
                    vm.frames[dispatch.frame].function,
                    cache_site,
                    matches!(&probe, quench_runtime::vm::object::FieldCacheProbe::Hit(_)),
                );
            }
            if let quench_runtime::vm::object::FieldCacheProbe::Hit(value) = probe {
                let frame = &mut vm.frames[dispatch.frame];
                if instruction.returns_from_frame() {
                    frame.pc = pc;
                    frame.pc_is_resume = false;
                    return Ok(JsCalloutStep::Stop(JsNativeStep {
                        instruction_pc: pc,
                        next_pc,
                        result: Ok(quench_runtime::vm::StepResult::Return(value)),
                    }));
                }
                let destination = frame
                    .registers
                    .get_mut(usize::from(instruction.result_register()))
                    .ok_or_else(|| {
                        JsError::validation("native JS field result register is invalid".into())
                    })?;
                *destination = value;
                frame.pc = next_pc;
                frame.pc_is_resume = true;
                return Ok(JsCalloutStep::Continue(next_pc));
            }
        }

        // merge: HEAD's js field store is a named store through a register receiver (`base: Some`).
        if !SINGLE_OPERATION
            && matches!(
                quench_runtime::staged::Operation::<u64, ()>::of(instruction),
                Some(quench_runtime::staged::Operation::SetField { base: Some(_), .. })
            )
            && instruction.result_flags() == 0
            && !instruction.returns_from_frame()
            && next_pc < body.code.len()
            && let (Some(receiver), Some(value)) = (
                vm.frames[dispatch.frame]
                    .registers
                    .get(usize::from(instruction.register_b()))
                    .copied(),
                vm.frames[dispatch.frame]
                    .registers
                    .get(usize::from(instruction.register_a()))
                    .copied(),
            )
        {
            let hit = vm.cached_field_store_hit(
                program,
                receiver,
                instruction.atom_index(),
                value,
                instruction.cache_site_index(),
            );
            if vm.programs.js_jit_diagnostics_enabled() {
                vm.programs.record_js_jit_field_store_cache_probe(
                    dispatch.program_id,
                    vm.frames[dispatch.frame].function,
                    hit,
                );
            }
            if hit {
                let frame = &mut vm.frames[dispatch.frame];
                frame.pc = next_pc;
                frame.pc_is_resume = true;
                return Ok(JsCalloutStep::Continue(next_pc));
            }
        }

        let frame_depth = vm.frames.len();
        let frame_function = vm.frames[dispatch.frame].function;
        let mut current_pc = pc;
        let mut current_instruction = instruction;
        let mut next = next_pc;
        loop {
            let layout = current_instruction.op().control_flow_layout();
            let is_call = meaning_compiled::is_ordinary_call(current_instruction);
            let diagnostics_enabled = is_call && vm.programs.js_jit_diagnostics_enabled();
            let direct_call_target = if diagnostics_enabled && is_call {
                vm.frames[dispatch.frame]
                    .registers
                    .get(usize::from(current_instruction.register_b()))
                    .copied()
                    .and_then(|callee| vm.function_record(callee))
                    .and_then(|record| match &record.kind {
                        quench_runtime::tier_surface::FunctionKind::User(program, function) => {
                            Some((program.raw(), *function))
                        }
                        _ => None,
                    })
            } else {
                None
            };
            let sample_call = diagnostics_enabled
                && is_call
                && vm.programs.should_sample_js_jit_call_site(
                    dispatch.program_id,
                    vm.frames[dispatch.frame].function,
                    current_pc,
                    current_instruction.op(),
                );
            let call_sample_started = sample_call.then(std::time::Instant::now);
            let capture = if matches!(
                quench_runtime::staged::Operation::<u64, ()>::of(current_instruction),
                Some(quench_runtime::staged::Operation::LoadCapture { .. })
            ) {
                vm.cached_direct_capture(
                    dispatch.frame,
                    current_instruction.capture_depth(),
                    current_instruction.capture_slot(),
                )
            } else {
                None
            };
            // Static AOT helpers and JIT dispatch offer the same guarded frame
            // transition before falling back to the call's semantic operation.
            let in_loop_call = if dispatch.allow_inline_calls && is_call {
                vm.try_inline_user_call(program, dispatch.frame, current_instruction, next)
            } else {
                None
            };
            // A pushed call is the shared frame transition however it then completes.
            let pushed = diagnostics_enabled
                && matches!(
                    in_loop_call,
                    Some(Ok(quench_runtime::vm::StepResult::PushFrame { .. }))
                );
            let in_loop_call = in_loop_call.map(|step| {
                vm.complete_pushed_call(program, dispatch.frame, current_instruction, step)
            });
            let step = if let Some(value) = capture {
                let destination = vm.frames[dispatch.frame]
                    .registers
                    .get_mut(usize::from(current_instruction.result_register()))
                    .ok_or_else(|| {
                        JsError::validation("native JS capture result register is invalid".into())
                    })?;
                *destination = value;
                Ok(quench_runtime::vm::StepResult::Continue)
            } else if let Some(step) = in_loop_call {
                step
            } else if SINGLE_OPERATION {
                (operation
                    .as_ref()
                    .expect("validated semantic operation")
                    .execute)(
                    vm,
                    program,
                    dispatch.frame,
                    current_instruction,
                    &mut next,
                    dispatch.allow_inline_calls,
                )
            } else {
                (Vm::resolve_step_operation(current_instruction.op()))(
                    vm,
                    program,
                    dispatch.frame,
                    current_instruction,
                    &mut next,
                    dispatch.allow_inline_calls,
                )
            };
            // A construction the operation pushed completes as a pushed call does.
            let step = if meaning_compiled::is_construct(current_instruction)
                && dispatch.allow_inline_calls
            {
                vm.complete_pushed_call(program, dispatch.frame, current_instruction, step)
            } else {
                step
            };
            if is_call && diagnostics_enabled {
                let outcome = match &step {
                    _ if pushed => quench_runtime::vm::program_store::JsJitCallOutcome::PushFrame,
                    Ok(quench_runtime::vm::StepResult::Continue) => {
                        quench_runtime::vm::program_store::JsJitCallOutcome::Continue
                    }
                    Ok(quench_runtime::vm::StepResult::TailCall) => {
                        quench_runtime::vm::program_store::JsJitCallOutcome::TailCall
                    }
                    Ok(
                        quench_runtime::vm::StepResult::PushFrame { .. }
                        | quench_runtime::vm::StepResult::ResumeFrames(_),
                    ) => quench_runtime::vm::program_store::JsJitCallOutcome::PushFrame,
                    Ok(quench_runtime::vm::StepResult::Return(_)) => {
                        quench_runtime::vm::program_store::JsJitCallOutcome::Return
                    }
                    Ok(quench_runtime::vm::StepResult::Suspend(
                        quench_runtime::vm::Suspended::Await { .. },
                    )) => quench_runtime::vm::program_store::JsJitCallOutcome::Await,
                    Ok(quench_runtime::vm::StepResult::Suspend(
                        quench_runtime::vm::Suspended::Yield { .. },
                    )) => quench_runtime::vm::program_store::JsJitCallOutcome::Yield,
                    Err(_) => quench_runtime::vm::program_store::JsJitCallOutcome::Error,
                };
                vm.programs.record_js_jit_call_site(
                    dispatch.program_id,
                    frame_function,
                    current_pc,
                    current_instruction.op(),
                    direct_call_target,
                    outcome,
                    call_sample_started.map(|started| {
                        u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
                    }),
                );
            }
            match step {
                Ok(quench_runtime::vm::StepResult::Continue) => {
                    if next >= body.code.len() {
                        vm.frames[dispatch.frame].pc = current_pc;
                        vm.frames[dispatch.frame].pc_is_resume = false;
                        return Ok(JsCalloutStep::Stop(JsNativeStep {
                            instruction_pc: current_pc,
                            next_pc: next,
                            result: Err(JsError::validation(
                                "native JS continuation is outside its function".into(),
                            )),
                        }));
                    }
                    let frame = &mut vm.frames[dispatch.frame];
                    frame.pc = next;
                    frame.pc_is_resume = true;
                    if !js_native_frame_storage_unchanged(frame, dispatch) {
                        // The operation ran once. Return the transition to the
                        // frame owner at its already-computed successor.
                        frame.js_jit_skip_entry_once = next == 0;
                        vm.active_registers = frame.registers.as_mut_ptr();
                        return Ok(JsCalloutStep::Stop(JsNativeStep {
                            instruction_pc: current_pc,
                            next_pc: next,
                            result: Ok(quench_runtime::vm::StepResult::Continue),
                        }));
                    }
                    if vm.frames.len() != frame_depth
                        || vm.frames[dispatch.frame].function != frame_function
                    {
                        // Do not carry a native continuation across a call or
                        // return that changed the active VM frame.
                        return Ok(JsCalloutStep::Stop(JsNativeStep {
                            instruction_pc: current_pc,
                            next_pc: next,
                            result: Ok(quench_runtime::vm::StepResult::Continue),
                        }));
                    }

                    let fallthrough = layout == ControlFlowLayout::Fallthrough
                        && next == current_pc.saturating_add(1);
                    if SINGLE_OPERATION || !fallthrough {
                        // Only generated code consumes these raw views. A stopped
                        // dispatch discards them, and a batched VM operation will
                        // refresh once at the boundary before native execution.
                        dispatch.refresh_heap_bases(vm, program);
                        return Ok(JsCalloutStep::Continue(next));
                    }

                    current_pc = next;
                    let Some(packed) = body.code.get(current_pc).copied() else {
                        return Ok(JsCalloutStep::Stop(JsNativeStep {
                            instruction_pc: current_pc,
                            next_pc: current_pc,
                            result: Err(JsError::validation(
                                "native JS continuation is outside function".into(),
                            )),
                        }));
                    };
                    current_instruction = body.widened(packed);
                    next = current_pc
                        .checked_add(1)
                        .ok_or_else(|| JsError::validation("native JS PC overflow".into()))?;
                    let frame = &mut vm.frames[dispatch.frame];
                    frame.pc = current_pc;
                    frame.pc_is_resume = false;
                    if let Err(error) = vm.check_execution_interrupt() {
                        return Ok(JsCalloutStep::Stop(JsNativeStep {
                            instruction_pc: current_pc,
                            next_pc: next,
                            result: Err(error),
                        }));
                    }
                }
                result => {
                    return Ok(JsCalloutStep::Stop(JsNativeStep {
                        instruction_pc: current_pc,
                        next_pc: next,
                        result,
                    }));
                }
            }
        }
    }));
    ACTIVE_CONTEXT.with(|current| current.set(active));
    if let Some(previous) = entered_from.get().filter(|_| !pushed_a_frame(&called)) {
        // SAFETY: the context's VM outlives the callout.
        unsafe { &mut *context_ref.vm.cast::<Vm>() }.set_active_program(previous);
    }

    match called {
        Ok(Ok(JsCalloutStep::Continue(next))) => {
            // SAFETY: generated code supplies a valid result word.
            unsafe { result.write(next as u64) };
            0
        }
        Ok(Ok(JsCalloutStep::Stop(step))) => {
            // SAFETY: the adapter payload is unique to this native entry.
            unsafe { stopped::<SINGLE_OPERATION>(context_ref, step, result) }
        }
        Ok(Err(error)) => {
            let pc = usize::try_from(function).unwrap_or(0);
            let step = JsNativeStep {
                instruction_pc: pc,
                next_pc: pc.saturating_add(1),
                result: Err(error),
            };
            // SAFETY: as above.
            unsafe { stopped::<SINGLE_OPERATION>(context_ref, step, result) }
        }
        Err(panic) => {
            context_ref.raised = Some(Raised::Panic(panic));
            RAISED_STATUS
        }
    }
}

/// A callout's stop: a semantic entry's (`SINGLE_OPERATION`, run by an image body's generic row) in
/// the body's own protocol (`semantic_stop::settle`); the dynamic step's as its step in the payload.
///
/// # Safety
/// The context's VM and adapter payload are live and unborrowed; `result` is writable.
#[cfg(feature = "native-execution")]
pub(super) unsafe fn stopped<const SINGLE_OPERATION: bool>(
    context: &mut CallContext,
    step: JsNativeStep,
    result: *mut u64,
) -> i64 {
    // SAFETY: as the caller promises.
    let dispatch = unsafe { &mut *context.adapter_payload.cast::<JsStepDispatch>() };
    let (status, word) = if SINGLE_OPERATION {
        semantic_stop::settle(unsafe { &mut *context.vm.cast::<Vm>() }, dispatch, step)
    } else {
        dispatch.outcome = Some(step);
        (i64::from(NATIVE_JS_STOPPED), 0)
    };
    unsafe { result.write(word) };
    status
}
