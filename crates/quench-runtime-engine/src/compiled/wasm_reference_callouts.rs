//! Reference callouts: compiled Wasm calling through a reference or table slot, counted per site.

use super::*;

mod reference_site_counts;
use reference_site_counts::note_reference_call_site;

/// The words one generated reference call passes: the table binding, index, signature, diagnostic
/// site, and the frame's argument and result buffers.
#[derive(Clone, Copy)]
struct ReferenceCall {
    table_slot: u64,
    index: u64,
    signature_index: u64,
    site: u64,
    args: *const u64,
    out: *mut u64,
}

/// The callee an indirect call resolved to, and the Wasm signature it has to satisfy.
struct IndirectTarget {
    callee: Value,
    params: smallvec::SmallVec<[quench_runtime::WasmType; 8]>,
    result_type: Option<quench_runtime::WasmType>,
    same_program_function: Option<(ProgramId, u32, Value)>,
}

impl IndirectTarget {
    /// The callee's function when it lives in the calling instance's own environment.
    fn same_instance_function(&self, env: Value) -> Option<u32> {
        self.same_program_function
            .filter(|(_, _, target_env)| *target_env == env)
            .map(|(_, function, _)| function)
    }
}

/// What one reference callout observed, read back once the guarded call has returned.
#[derive(Default)]
struct CallProbe {
    native_target_hit: bool,
    same_artifact_direct_hit: bool,
    target_same_artifact_native: bool,
    reference_target_function: Option<usize>,
    direct_target_root: Option<quench_runtime::RootId>,
    direct_status: Option<u32>,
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
    context: &CallContext,
    probe: &mut CallProbe,
    target: &IndirectTarget,
    call: ReferenceCall,
) -> Result<(), JsError> {
    // SAFETY: the generated call frame stores one word per parameter.
    let values = unsafe { fallback_arguments(vm, &target.params, call.args) }?;
    let compiled_result =
        target
            .same_program_function
            .and_then(|(target_program, function, env)| {
                vm.run_compiled(target_program, env, function, &values)
            });
    probe.native_target_hit = compiled_result.is_some();
    if DIAGNOSTICS
        && probe.native_target_hit
        && let Some(function) = probe.reference_target_function
    {
        record_native_target_artifact(
            vm,
            context.program,
            context.compiled,
            function,
            &mut probe.target_same_artifact_native,
        );
    }
    let result = match compiled_result {
        Some(result) => result?,
        None => call_interpreted_target(vm, context.program, target.callee, &values)?,
    };
    let bits = wasm_call_vm::result_bits(vm, context.program, result, target.result_type)?;
    // SAFETY: `out` points into the result word emitted for this helper.
    unsafe { *call.out = bits };
    Ok(())
}

/// Reads the generated frame's argument words as Wasm values, rejecting parameter types with no kind.
unsafe fn fallback_arguments(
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

/// Runs a target that has no native entry through the interpreter's call path.
fn call_interpreted_target(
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

/// Records whether the native target a fallback call reached belongs to the calling artifact.
fn record_native_target_artifact(
    vm: &Vm,
    program: ProgramId,
    caller: *const CompiledProgram,
    function: usize,
    target_same_artifact_native: &mut bool,
) {
    *target_same_artifact_native = compiled_reference_target(vm, program, function, caller)
        .is_some_and(|compiled| runs_in_artifact(caller, &compiled));
}

/// Whether `compiled` is the artifact that is running, so a call into it stays inside that artifact.
fn runs_in_artifact(running: *const CompiledProgram, compiled: &Rc<CompiledProgram>) -> bool {
    !running.is_null() && std::ptr::eq(running, Rc::as_ptr(compiled))
}

/// Checks the call's table and signature words, then resolves the callee and the signature it must meet.
fn resolve_indirect_target(
    vm: &Vm,
    context: &CallContext,
    call: ReferenceCall,
) -> Result<IndirectTarget, JsError> {
    let program = context.program;
    let table_slot = u32::try_from(call.table_slot)
        .map_err(|_| wasm_callout_error("invalid Wasm table binding"))?;
    let signature_index = u32::try_from(call.signature_index)
        .map_err(|_| wasm_callout_error("invalid Wasm signature index"))?;
    let table = vm
        .heap_reads()
        .environment_slot(context.env, table_slot as usize)
        .ok_or_else(|| wasm_callout_error("invalid Wasm table binding"))?;
    let callee = vm.wasm_indirect_target(program, table, call.index, signature_index)?;
    let (params, result_type) = wasm_signature_shape(vm, program, signature_index)?;
    let same_program_function = same_program_user_function(vm, program, callee);
    Ok(IndirectTarget {
        callee,
        params,
        result_type,
        same_program_function,
    })
}

/// The parameter and result types of a Wasm signature, copied out of the program's signature table.
fn wasm_signature_shape(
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
    Ok((
        signature
            .params
            .iter()
            .copied()
            .collect::<smallvec::SmallVec<[quench_runtime::WasmType; 8]>>(),
        signature.results.first().copied(),
    ))
}

/// The callee's function id when it is a user function of `program`.
fn same_program_user_function(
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

/// Records the same-instance function an indirect site reached, while the running artifact is live.
fn note_same_instance_target(context: &CallContext, site: u64, function: Option<u32>) {
    if let Some(function) = function
        && !context.compiled.is_null()
        && let Ok(site) = usize::try_from(site)
    {
        // SAFETY: the running artifact outlives its own call.
        unsafe { &*context.compiled }.note_indirect_target(site, function);
    }
}

/// Enters the same-instance compiled target directly, returning `false` when the call must fall back.
unsafe fn enter_same_instance_target<const DIAGNOSTICS: bool>(
    vm_pointer: *mut Vm,
    context: &mut CallContext,
    probe: &mut CallProbe,
    target: &IndirectTarget,
    call: ReferenceCall,
) -> Result<bool, JsError> {
    let vm = unsafe { &mut *vm_pointer };
    let program = context.program;
    let Some((compiled, function, entry, memory, record)) = target
        .same_instance_function(context.env)
        .and_then(|function| {
            let compiled =
                compiled_reference_target(vm, program, function as usize, context.compiled)?;
            direct_reference_entry(
                vm,
                compiled,
                function as usize,
                (context.env, program),
                context.memory,
                Some((&target.params, target.result_type)),
            )
        })
    else {
        return Ok(false);
    };
    // A re-entrant import can mutate the table and collect while this body is
    // running. Keep its function cell alive until the call returns.
    probe.direct_target_root = Some(vm.hold_root(target.callee));
    let status = unsafe {
        run_direct_activation::<DIAGNOSTICS>(
            context, probe, &compiled, function, entry, memory, record, call,
        )
    }?;
    probe.direct_status = Some(status);
    Ok(true)
}

/// Runs the same-instance compiled body on a nested context and returns its raw status word.
unsafe fn run_direct_activation<const DIAGNOSTICS: bool>(
    context: &CallContext,
    probe: &mut CallProbe,
    compiled: &Rc<CompiledProgram>,
    function: usize,
    entry: WasmEntry,
    (base, length): (u64, u64),
    record: *const InstanceContext,
    call: ReferenceCall,
) -> Result<u32, JsError> {
    let native_entry_should_sample = compiled.note_direct_reference_entry(function);
    let mut nested = context.nested_entry();
    // SAFETY: the record belongs to the environment the target runs in.
    nested.enter(unsafe { &*record });
    probe.native_target_hit = true;
    if DIAGNOSTICS {
        probe.same_artifact_direct_hit = runs_in_artifact(context.compiled, compiled);
        probe.target_same_artifact_native = probe.same_artifact_direct_hit;
    }
    let native_entry_sample_started = native_entry_should_sample.then(std::time::Instant::now);
    // SAFETY: the table/signature resolver ran first; same program, exact
    // instance environment, and exact scalar signature were checked above. The
    // caller's raw argument/result buffers have the Wasm ABI shape expected by
    // this compiled entry, and `compiled` keeps its executable mapping alive for
    // the duration of the call.
    let status = unsafe { enter_wasm(&mut nested, base, length, call.args, call.out, entry) };
    if let Some(started) = native_entry_sample_started {
        compiled.finish_native_entry_sample(function, started);
    }
    if status == RAISED_STATUS as u32 {
        return Err(raised_callee_error(&mut nested));
    }
    Ok(status)
}

/// The error a raising nested activation left in its context; a raised panic resumes unwinding here.
fn raised_callee_error(nested: &mut CallContext) -> JsError {
    match nested.raised.take() {
        Some(Raised::Error(error)) => error,
        Some(Raised::Panic(panic)) => std::panic::resume_unwind(panic),
        None => wasm_callout_error("compiled indirect callee raised without an error"),
    }
}

/// Resolves the indirect call, then enters its target directly or through the fallback.
unsafe fn guarded_reference_call<const DIAGNOSTICS: bool>(
    context: &mut CallContext,
    probe: &mut CallProbe,
    vm_pointer: *mut Vm,
    call: ReferenceCall,
) -> Result<(), JsError> {
    // Do all heap/program inspection before entering native code. The VM is
    // re-entered through callouts, so no `&mut Vm` may live across that boundary.
    let target = {
        let vm = unsafe { &*vm_pointer };
        let target = resolve_indirect_target(vm, context, call)?;
        note_same_instance_target(
            context,
            call.site,
            target.same_instance_function(context.env),
        );
        target
    };
    if DIAGNOSTICS {
        probe.reference_target_function = target
            .same_program_function
            .as_ref()
            .map(|(_, function, _)| *function as usize);
    }
    if unsafe {
        enter_same_instance_target::<DIAGNOSTICS>(vm_pointer, context, probe, &target, call)
    }? {
        return Ok(());
    }
    // SAFETY: the generated call passes one argument word per parameter of `params` and
    // a result word for `result_type`, the shape the fallback reads and writes.
    unsafe {
        reference_callout_fallback::<DIAGNOSTICS>(&mut *vm_pointer, context, probe, &target, call)
    }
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
    let call = ReferenceCall {
        table_slot,
        index,
        signature_index,
        site,
        args,
        out,
    };
    let mut probe = CallProbe::default();
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: the context, VM pointer, and call words are the ones this callout was entered with.
        unsafe { guarded_reference_call::<DIAGNOSTICS>(context, &mut probe, vm_pointer, call) }
    }));
    ACTIVE_CONTEXT.with(|current| current.set(active));
    unsafe { settle_reference_call::<DIAGNOSTICS>(context, vm_pointer, site, probe, called) }
}

/// Releases the call's root, counts it when diagnosing, and returns the status generated code sees.
unsafe fn settle_reference_call<const DIAGNOSTICS: bool>(
    context: &mut CallContext,
    vm_pointer: *mut Vm,
    site: u64,
    probe: CallProbe,
    called: std::thread::Result<Result<(), JsError>>,
) -> i64 {
    let vm = unsafe { &mut *vm_pointer };
    if let Some(root) = probe.direct_target_root {
        vm.drop_root(root);
    }
    if DIAGNOSTICS {
        note_reference_call_site(
            context,
            site,
            probe.native_target_hit,
            probe.same_artifact_direct_hit,
            probe.reference_target_function,
            probe.target_same_artifact_native,
        );
    }
    refresh_memory_length(context, vm);
    refresh_wasm_gc_records(context, vm);
    probe
        .direct_status
        .map_or_else(|| finish_callout(context, called), i64::from)
}
