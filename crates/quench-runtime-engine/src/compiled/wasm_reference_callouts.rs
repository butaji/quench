//! Reference callouts: compiled Wasm calling through a reference or table slot, counted per site.

use super::*;

fn note_reference_call_site(
    context: &CallContext,
    site: u64,
    native: bool,
    same_artifact_direct: bool,
    target_function: Option<usize>,
    target_same_artifact_native: bool,
) {
    let Ok(site) = usize::try_from(site) else {
        return;
    };
    if context.reference_call_sites.is_null() || site >= context.reference_call_site_count {
        return;
    }
    // SAFETY: diagnostic call sites are a stable vector owned by the compiled
    // program for the full native invocation, and generated ids are assigned
    // from that vector at compile time.
    let counts = unsafe { &*context.reference_call_sites.add(site) };
    let mut updated = counts.counts.get();
    updated.total = updated.total.saturating_add(1);
    if native {
        updated.native = updated.native.saturating_add(1);
    } else {
        updated.fallback = updated.fallback.saturating_add(1);
    }
    if same_artifact_direct {
        updated.same_artifact_direct = updated.same_artifact_direct.saturating_add(1);
    }
    counts.counts.set(updated);
    if let Some(function) = target_function {
        let mut targets = counts.targets.borrow_mut();
        let target_index = if let Some(target_index) = targets
            .iter()
            .position(|target| target.function == function)
        {
            target_index
        } else {
            targets.push(ReferenceCallTargetCounts {
                function,
                ..ReferenceCallTargetCounts::default()
            });
            targets.len() - 1
        };
        let target = &mut targets[target_index];
        target.total = target.total.saturating_add(1);
        if native {
            target.native = target.native.saturating_add(1);
        }
        if native && target_same_artifact_native {
            target.same_artifact_native = target.same_artifact_native.saturating_add(1);
        }
    }
}

/// Resolve, check, and invoke an indirect table target in one VM callout.
pub(super) unsafe extern "C" fn reference_callout(
    context: *mut CallContext,
    table_slot: u64,
    index: u64,
    signature_index: u64,
    site: u64,
    args: *const u64,
    out: *mut u64,
) -> i64 {
    // A stable call-site id is present even without diagnostics so the VM can
    // find the per-site monomorphic cache without a hash lookup.
    unsafe {
        reference_callout_inner::<false>(
            context,
            table_slot,
            index,
            signature_index,
            site,
            args,
            out,
        )
    }
}

/// Diagnostic-only reference callout. Its extra site id is emitted only when
/// Wasm JIT diagnostics were enabled at compilation time.
pub(super) unsafe extern "C" fn diagnostic_reference_callout(
    context: *mut CallContext,
    table_slot: u64,
    index: u64,
    signature_index: u64,
    site: u64,
    args: *const u64,
    out: *mut u64,
) -> i64 {
    unsafe {
        reference_callout_inner::<true>(
            context,
            table_slot,
            index,
            signature_index,
            site,
            args,
            out,
        )
    }
}

/// Calls an indirect target with no direct native entry and stores its scalar result at `out`.
#[cold]
#[inline(never)]
unsafe fn reference_callout_fallback<const DIAGNOSTICS: bool>(
    vm: &mut Vm,
    program: ProgramId,
    caller: *const CompiledProgram,
    callee: Value,
    same_program_function: Option<(ProgramId, u32, Value)>,
    params: &[quench_runtime::WasmType],
    result_type: Option<quench_runtime::WasmType>,
    reference_target_function: Option<usize>,
    args: *const u64,
    out: *mut u64,
    native_target_hit: &mut bool,
    target_same_artifact_native: &mut bool,
) -> Result<(), JsError> {
    let mut values: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
    for (offset, ty) in params.iter().enumerate() {
        Kind::of(*ty).ok_or_else(|| JsError::validation("unsupported Wasm call parameter".into()))?;
        // SAFETY: the generated call frame stores one word per parameter.
        let bits = unsafe { *args.add(offset) };
        values.push(wasm_word_value(vm, *ty, bits));
    }
    let compiled_result = same_program_function.and_then(|(target_program, function, env)| {
        vm.run_compiled(target_program, env, function, &values)
    });
    *native_target_hit = compiled_result.is_some();
    if DIAGNOSTICS
        && *native_target_hit
        && let Some(function) = reference_target_function
    {
        let target_compiled = compiled_reference_target(vm, program, function, caller);
        *target_same_artifact_native = !caller.is_null()
            && target_compiled
                .as_ref()
                .is_some_and(|compiled| std::ptr::eq(caller, Rc::as_ptr(compiled)));
    }
    let result = match compiled_result {
        Some(result) => result?,
        None => {
            let code = vm
                .programs
                .get(program)
                .ok_or_else(|| JsError::validation("missing Wasm program".into()))?;
            let receiver = vm
                .programs
                .constant(program, VOID_RESULT_CONSTANT)
                .ok_or_else(|| JsError::validation("missing Wasm void constant".into()))?;
            vm.call_value(&code, callee, receiver, &values)?
        }
    };
    let bits = wasm_call_vm::result_bits(vm, program, result, result_type)?;
    // SAFETY: `out` points into the result word emitted for this helper.
    unsafe { *out = bits };
    Ok(())
}

/// Shared implementation, monomorphized so ordinary callouts have no
/// diagnostic counter branch or extra site lookup.
unsafe fn reference_callout_inner<const DIAGNOSTICS: bool>(
    context: *mut CallContext,
    table_slot: u64,
    index: u64,
    signature_index: u64,
    site: u64,
    args: *const u64,
    out: *mut u64,
) -> i64 {
    // SAFETY: generated code passes the context, table binding, table index,
    // signature index, argument words, and output storage for this call.
    let context = unsafe { &mut *context };
    note_compiled_callout(context.reference_callouts);
    let vm_pointer = context.vm.cast::<Vm>();
    let active = ACTIVE_CONTEXT.with(|current| current.replace(std::ptr::null_mut()));
    let program = context.program;
    let mut native_target_hit = false;
    let mut same_artifact_direct_hit = false;
    let mut target_same_artifact_native = false;
    let mut reference_target_function = None;
    let mut direct_target_root = None;
    let mut direct_status = None;
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (callee, params, result_type, same_program_function, direct_entry) = {
            // Do all heap/program inspection before entering native code. The
            // VM is re-entered through callouts, so no `&mut Vm` may live
            // across that boundary.
            let vm = unsafe { &mut *vm_pointer };
            let table_slot = u32::try_from(table_slot)
                .map_err(|_| wasm_callout_error("invalid Wasm table binding"))?;
            let signature_index = u32::try_from(signature_index)
                .map_err(|_| wasm_callout_error("invalid Wasm signature index"))?;
            let table = vm
                .heap_reads()
                .environment_slot(context.env, table_slot as usize)
                .ok_or_else(|| wasm_callout_error("invalid Wasm table binding"))?;
            let callee = vm.wasm_indirect_target(program, table, index, signature_index)?;
            let (params, result_type) = {
                let signature = vm
                    .programs
                    .wasm_signatures(program)
                    .and_then(|signatures| signatures.type_signature(signature_index))
                    .ok_or_else(|| wasm_callout_error("invalid Wasm signature index"))?;
                (
                    signature
                        .params
                        .iter()
                        .copied()
                        .collect::<smallvec::SmallVec<[quench_runtime::WasmType; 8]>>(),
                    signature.results.first().copied(),
                )
            };
            let same_program_function = match vm.function_record(callee) {
                Some(FunctionRecord {
                    kind: quench_runtime::tier_surface::FunctionKind::User(target_program, function),
                    env,
                    ..
                }) if *target_program == program => Some((*target_program, *function, *env)),
                _ => None,
            };
            let same_instance_function = same_program_function
                .filter(|(_, _, target_env)| *target_env == context.env)
                .map(|(_, function, _)| function);
            if let Some(function) = same_instance_function
                && !context.compiled.is_null()
                && let Ok(site) = usize::try_from(site)
            {
                // SAFETY: the running artifact outlives its own call.
                unsafe { &*context.compiled }.note_indirect_target(site, function);
            }
            let direct_entry = same_instance_function.and_then(|function| {
                let compiled =
                    compiled_reference_target(vm, program, function as usize, context.compiled)?;
                direct_reference_entry(
                    vm,
                    compiled,
                    function as usize,
                    (context.env, program),
                    context.memory,
                    Some((&params, result_type)),
                )
            });
            (callee, params, result_type, same_program_function, direct_entry)
        };
        if DIAGNOSTICS {
            reference_target_function = direct_entry.as_ref().map(|entry| entry.1).or_else(|| {
                same_program_function
                    .as_ref()
                    .map(|(_, function, _)| *function as usize)
            });
        }
        if let Some((
            compiled,
            function,
            entry,
            (base, length),
            record,
        )) = direct_entry
        {
            // A re-entrant import can mutate the table and collect while this
            // body is running. Keep its function cell alive until the call
            // returns.
            let callee_root = unsafe { &mut *vm_pointer }.hold_root(callee);
            direct_target_root = Some(callee_root);
            let native_entry_should_sample = compiled.note_direct_reference_entry(function);
            let mut nested = context.nested_entry();
            // SAFETY: the record belongs to the environment the target runs in.
            nested.enter(unsafe { &*record });
            // SAFETY: the table/signature resolver ran first; same program,
            // exact instance environment, and exact scalar signature were
            // checked above. The caller's raw argument/result buffers have
            // the Wasm ABI shape expected by this compiled entry, and `compiled`
            // keeps its executable mapping alive for the duration of the call.
            native_target_hit = true;
            if DIAGNOSTICS {
                same_artifact_direct_hit = !context.compiled.is_null()
                    && std::ptr::eq(context.compiled, Rc::as_ptr(&compiled));
                target_same_artifact_native = same_artifact_direct_hit;
            }
            let native_entry_sample_started =
                native_entry_should_sample.then(std::time::Instant::now);
            // SAFETY: as the direct path's call; the nested context outlives the call.
            let status = unsafe {
                enter_wasm(
                    &mut nested,
                    base,
                    length,
                    args,
                    out,
                    entry,
                )
            };
            if let Some(started) = native_entry_sample_started {
                compiled.finish_native_entry_sample(function, started);
            }
            if status == RAISED_STATUS as u32 {
                match nested.raised.take() {
                    Some(Raised::Error(error)) => return Err(error),
                    Some(Raised::Panic(panic)) => std::panic::resume_unwind(panic),
                    None => {
                        return Err(wasm_callout_error("compiled indirect callee raised without an error"));
                    }
                }
            }
            direct_status = Some(status);
            return Ok(());
        }

        let vm = unsafe { &mut *vm_pointer };
        // SAFETY: the generated call passes one argument word per parameter of `params` and
        // a result word for `result_type`, the shape the fallback reads and writes.
        unsafe {
            reference_callout_fallback::<DIAGNOSTICS>(
                vm,
                program,
                context.compiled,
                callee,
                same_program_function,
                &params,
                result_type,
                reference_target_function,
                args,
                out,
                &mut native_target_hit,
                &mut target_same_artifact_native,
            )
        }?;
        Ok(())
    }));
    ACTIVE_CONTEXT.with(|current| current.set(active));
    let vm = unsafe { &mut *vm_pointer };
    if let Some(root) = direct_target_root {
        vm.drop_root(root);
    }
    if DIAGNOSTICS {
        note_reference_call_site(
            context,
            site,
            native_target_hit,
            same_artifact_direct_hit,
            reference_target_function,
            target_same_artifact_native,
        );
    }
    refresh_memory_length(context, vm);
    refresh_wasm_gc_records(context, vm);
    direct_status.map_or_else(|| finish_callout(context, called), i64::from)
}
