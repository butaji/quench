//! Reference callouts: compiled Wasm calling through a reference or table slot, counted per site.

use super::*;

/// What one reference callout learned about its target, for the per-site counts.
#[derive(Default)]
struct TargetHits {
    native: bool,
    same_artifact_direct: bool,
    same_artifact_native: bool,
}

/// What one reference callout carries from its target's resolution to its return.
#[derive(Default)]
struct CalloutState {
    hits: TargetHits,
    reference_target_function: Option<usize>,
    direct_target_root: Option<RootId>,
    direct_status: Option<u32>,
}

/// The indirect target of a reference call, read from the VM's heap before native code runs.
struct ResolvedReference {
    callee: Value,
    params: smallvec::SmallVec<[quench_runtime::WasmType; 8]>,
    result_type: Option<quench_runtime::WasmType>,
    same_program_function: Option<(ProgramId, u32, Value)>,
    same_instance: Option<u32>,
}

fn note_reference_call_site(context: &CallContext, site: u64, state: &CalloutState) {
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
    let hits = &state.hits;
    let mut updated = counts.counts.get();
    updated.total = updated.total.saturating_add(1);
    if hits.native {
        updated.native = updated.native.saturating_add(1);
    } else {
        updated.fallback = updated.fallback.saturating_add(1);
    }
    if hits.same_artifact_direct {
        updated.same_artifact_direct = updated.same_artifact_direct.saturating_add(1);
    }
    counts.counts.set(updated);
    if let Some(function) = state.reference_target_function {
        note_reference_target(&counts.targets, function, hits);
    }
}

/// Counts one call of the target `function` at a site, adding its record on first use.
fn note_reference_target(
    targets: &std::cell::RefCell<Vec<ReferenceCallTargetCounts>>,
    function: usize,
    hits: &TargetHits,
) {
    let mut targets = targets.borrow_mut();
    let target_index = targets
        .iter()
        .position(|target| target.function == function)
        .unwrap_or_else(|| {
            targets.push(ReferenceCallTargetCounts {
                function,
                ..ReferenceCallTargetCounts::default()
            });
            targets.len() - 1
        });
    let target = &mut targets[target_index];
    target.total = target.total.saturating_add(1);
    if hits.native {
        target.native = target.native.saturating_add(1);
    }
    if hits.native && hits.same_artifact_native {
        target.same_artifact_native = target.same_artifact_native.saturating_add(1);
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
#[quench_macros::test_visible]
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

/// Reads the argument words of a call as VM values, one per parameter.
///
/// # Safety
///
/// `args` must hold one word per parameter of `params`.
unsafe fn reference_arguments(
    vm: &mut Vm,
    params: &[quench_runtime::WasmType],
    args: *const u64,
) -> Result<smallvec::SmallVec<[Value; 8]>, JsError> {
    let mut values: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
    for (offset, ty) in params.iter().enumerate() {
        Kind::of(*ty)
            .ok_or_else(|| JsError::validation("unsupported Wasm call parameter".into()))?;
        // SAFETY: the generated call frame stores one word per parameter.
        let bits = unsafe { *args.add(offset) };
        values.push(wasm_word_value(vm, *ty, bits));
    }
    Ok(values)
}

/// Whether the compiled body of the indirect target `function` is the artifact that calls it.
fn same_artifact_target(
    vm: &Vm,
    program: ProgramId,
    caller: *const CompiledProgram,
    function: usize,
) -> bool {
    let target_compiled = compiled_reference_target(vm, program, function, caller);
    !caller.is_null()
        && target_compiled
            .as_ref()
            .is_some_and(|compiled| std::ptr::eq(caller, Rc::as_ptr(compiled)))
}

/// Calls the indirect target `callee` through the VM's generic call, with the void receiver.
fn call_reference_through_vm(
    vm: &mut Vm,
    program: ProgramId,
    callee: Value,
    values: &[Value],
) -> Result<Value, JsError> {
    let code = vm
        .programs
        .get(program)
        .ok_or_else(|| JsError::validation("missing Wasm program".into()))?;
    let receiver = vm
        .programs
        .constant(program, VOID_RESULT_CONSTANT)
        .ok_or_else(|| JsError::validation("missing Wasm void constant".into()))?;
    vm.call_value(&code, callee, receiver, values)
}

/// Calls an indirect target with no direct native entry and stores its scalar result at `out`.
#[cold]
#[inline(never)]
unsafe fn reference_callout_fallback<const DIAGNOSTICS: bool>(
    vm: &mut Vm,
    context: &CallContext,
    resolved: &ResolvedReference,
    (args, out): (*const u64, *mut u64),
    state: &mut CalloutState,
) -> Result<(), JsError> {
    let (program, caller) = (context.program, context.compiled);
    // SAFETY: `args` holds one word per parameter of `params`, as the generated call passes.
    let values = unsafe { reference_arguments(vm, &resolved.params, args) }?;
    let compiled_result =
        resolved
            .same_program_function
            .and_then(|(target_program, function, env)| {
                vm.run_compiled(target_program, env, function, &values)
            });
    state.hits.native = compiled_result.is_some();
    if DIAGNOSTICS
        && state.hits.native
        && let Some(function) = state.reference_target_function
    {
        state.hits.same_artifact_native = same_artifact_target(vm, program, caller, function);
    }
    let result = match compiled_result {
        Some(result) => result?,
        None => call_reference_through_vm(vm, program, resolved.callee, &values)?,
    };
    let bits = wasm_call_vm::result_bits(vm, program, result, resolved.result_type)?;
    // SAFETY: `out` points into the result word emitted for this helper.
    unsafe { *out = bits };
    Ok(())
}

/// The callee an indirect call of `table_slot` at `index` reaches, checked against its signature.
fn indirect_callee(
    vm: &mut Vm,
    context: &CallContext,
    table_slot: u32,
    index: u64,
    signature_index: u32,
) -> Result<Value, JsError> {
    let table = vm
        .heap_reads()
        .environment_slot(context.env, table_slot as usize)
        .ok_or_else(|| wasm_callout_error("invalid Wasm table binding"))?;
    vm.wasm_indirect_target(context.program, table, index, signature_index)
}

/// The parameter and result types of the signature `signature_index` of `program`.
fn signature_shape(
    vm: &Vm,
    program: ProgramId,
    signature_index: u32,
) -> Result<
    (
        smallvec::SmallVec<[quench_runtime::WasmType; 8]>,
        Option<quench_runtime::WasmType>,
    ),
    JsError,
> {
    let signature = vm
        .programs
        .wasm_signatures(program)
        .and_then(|signatures| signatures.type_signature(signature_index))
        .ok_or_else(|| wasm_callout_error("invalid Wasm signature index"))?;
    let params = signature.params.iter().copied().collect();
    Ok((params, signature.results.first().copied()))
}

/// The program function `callee` is, when it is one of `program`'s own.
fn program_function_of(
    vm: &Vm,
    program: ProgramId,
    callee: Value,
) -> Option<(ProgramId, u32, Value)> {
    match vm.function_record(callee) {
        Some(FunctionRecord {
            kind: quench_runtime::tier_surface::FunctionKind::User(target_program, function),
            env,
            ..
        }) if *target_program == program => Some((*target_program, *function, *env)),
        _ => None,
    }
}

/// Resolves the indirect target of a call, reading the VM's heap before any native code runs.
fn resolve_reference_target(
    vm: &mut Vm,
    context: &CallContext,
    (table_slot, index, signature_index): (u64, u64, u64),
) -> Result<ResolvedReference, JsError> {
    let table_slot =
        u32::try_from(table_slot).map_err(|_| wasm_callout_error("invalid Wasm table binding"))?;
    let signature_index = u32::try_from(signature_index)
        .map_err(|_| wasm_callout_error("invalid Wasm signature index"))?;
    let callee = indirect_callee(vm, context, table_slot, index, signature_index)?;
    let (params, result_type) = signature_shape(vm, context.program, signature_index)?;
    let same_program_function = program_function_of(vm, context.program, callee);
    let same_instance = same_program_function
        .filter(|(_, _, target_env)| *target_env == context.env)
        .map(|(_, function, _)| function);
    Ok(ResolvedReference {
        callee,
        params,
        result_type,
        same_program_function,
        same_instance,
    })
}

/// Tells the compiled artifact that the call's site reached `function` of its own instance.
fn note_same_instance_target(context: &CallContext, site: u64, function: Option<u32>) {
    if let Some(function) = function
        && !context.compiled.is_null()
        && let Ok(site) = usize::try_from(site)
    {
        // SAFETY: the running artifact outlives its own call.
        unsafe { &*context.compiled }.note_indirect_target(site, function);
    }
}

/// Notes the same-instance compiled target a call enters: the root that keeps its function cell
/// alive, its counts, and the native call's hit.
fn note_direct_target<const DIAGNOSTICS: bool>(
    context: &CallContext,
    state: &mut CalloutState,
    (callee, compiled, function): (Value, &Rc<CompiledProgram>, usize),
) {
    state.direct_target_root = Some(unsafe { &mut *context.vm.cast::<Vm>() }.hold_root(callee));
    if DIAGNOSTICS {
        state.reference_target_function = Some(function);
        state.hits.same_artifact_direct =
            !context.compiled.is_null() && std::ptr::eq(context.compiled, Rc::as_ptr(compiled));
        state.hits.same_artifact_native = state.hits.same_artifact_direct;
    }
    state.hits.native = true;
}

/// The error a native callee raised into its nested context.
fn raised_callee_error(nested: &mut CallContext) -> JsError {
    match nested.raised.take() {
        Some(Raised::Error(error)) => error,
        Some(Raised::Panic(panic)) => std::panic::resume_unwind(panic),
        None => wasm_callout_error("compiled indirect callee raised without an error"),
    }
}

/// Runs the compiled body `entry` of `compiled` (function `function`) in the nested context of
/// its instance `record`, returning its status.
unsafe fn run_native_entry(
    context: &CallContext,
    compiled: &Rc<CompiledProgram>,
    (function, entry): (usize, WasmEntry),
    (base, length, record): (u64, u64, *const InstanceContext),
    (args, out): (*const u64, *mut u64),
) -> Result<u32, JsError> {
    let native_entry_should_sample = compiled.note_direct_reference_entry(function);
    let mut nested = context.nested_entry();
    // SAFETY: the record belongs to the environment the target runs in.
    nested.enter(unsafe { &*record });
    let sample_started = native_entry_should_sample.then(quench_runtime::clock::host_instant);
    // SAFETY: as the direct path's call; the nested context outlives the call.
    let status = unsafe { enter_wasm(&mut nested, base, length, args, out, entry) };
    if let Some(started) = sample_started {
        compiled.finish_native_entry_sample(function, started);
    }
    if status == RAISED_STATUS as u32 {
        return Err(raised_callee_error(&mut nested));
    }
    Ok(status)
}

/// Enters the same-instance compiled body of the resolved target when it has one. `false` leaves
/// the call to the VM.
unsafe fn enter_same_instance_target<const DIAGNOSTICS: bool>(
    context: &CallContext,
    resolved: &ResolvedReference,
    (args, out): (*const u64, *mut u64),
    state: &mut CalloutState,
) -> Result<bool, JsError> {
    // The VM is borrowed only to read the target: the native body re-enters it.
    let Some((compiled, function, entry, (base, length), record)) =
        resolved.same_instance.and_then(|function| {
            let vm = unsafe { &mut *context.vm.cast::<Vm>() };
            compiled_reference_target(vm, context.program, function as usize, context.compiled)
                .and_then(|compiled| {
                    direct_reference_entry(
                        vm,
                        compiled,
                        function as usize,
                        (context.env, context.program),
                        context.memory,
                        Some((resolved.params.as_slice(), resolved.result_type)),
                    )
                })
        })
    else {
        return Ok(false);
    };
    note_direct_target::<DIAGNOSTICS>(context, state, (resolved.callee, &compiled, function));
    let status = unsafe {
        run_native_entry(
            context,
            &compiled,
            (function, entry),
            (base, length, record),
            (args, out),
        )
    }?;
    state.direct_status = Some(status);
    Ok(true)
}

/// Resolves the target of a reference call and notes it: at its site, and as the diagnostic target.
unsafe fn resolve_callee<const DIAGNOSTICS: bool>(
    context: &CallContext,
    (table_slot, index, signature_index, site): (u64, u64, u64, u64),
    state: &mut CalloutState,
) -> Result<ResolvedReference, JsError> {
    // Do all heap/program inspection before entering native code. The
    // VM is re-entered through callouts, so no `&mut Vm` may live
    // across that boundary.
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    let resolved = resolve_reference_target(vm, context, (table_slot, index, signature_index))?;
    note_same_instance_target(context, site, resolved.same_instance);
    if DIAGNOSTICS {
        state.reference_target_function = resolved
            .same_program_function
            .as_ref()
            .map(|(_, function, _)| *function as usize);
    }
    Ok(resolved)
}

/// Runs one reference callout: its target is resolved, then entered natively when it has a
/// same-instance compiled body, else called through the VM.
unsafe fn run_reference_callout<const DIAGNOSTICS: bool>(
    context: &mut CallContext,
    (table_slot, index, signature_index, site): (u64, u64, u64, u64),
    (args, out): (*const u64, *mut u64),
    state: &mut CalloutState,
) -> Result<(), JsError> {
    let resolved = unsafe {
        resolve_callee::<DIAGNOSTICS>(context, (table_slot, index, signature_index, site), state)
    }?;
    let entered = unsafe {
        enter_same_instance_target::<DIAGNOSTICS>(context, &resolved, (args, out), state)
    }?;
    if entered {
        return Ok(());
    }
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    unsafe { reference_callout_fallback::<DIAGNOSTICS>(vm, context, &resolved, (args, out), state) }
}

/// Settles one callout once its target returned: releases its root, counts its site when
/// diagnostics are recorded, and refreshes the memory and GC records it may have changed.
fn settle_reference_callout<const DIAGNOSTICS: bool>(
    context: &mut CallContext,
    vm: &mut Vm,
    site: u64,
    state: &CalloutState,
) {
    if let Some(root) = state.direct_target_root {
        vm.drop_root(root);
    }
    if DIAGNOSTICS {
        note_reference_call_site(context, site, state);
    }
    refresh_memory_length(context, vm);
    refresh_wasm_gc_records(context, vm);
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
    let mut state = CalloutState::default();
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: as this function's: the context, argument words and output storage are this call's.
        unsafe {
            run_reference_callout::<DIAGNOSTICS>(
                context,
                (table_slot, index, signature_index, site),
                (args, out),
                &mut state,
            )
        }
    }));
    ACTIVE_CONTEXT.with(|current| current.set(active));
    let vm = unsafe { &mut *vm_pointer };
    settle_reference_callout::<DIAGNOSTICS>(context, vm, site, &state);
    state
        .direct_status
        .map_or_else(|| finish_callout(context, called), i64::from)
}
