//! Wasm callouts: finishing a callout, imported calls and the memory facts a callout refreshes.

use super::*;

pub(super) fn note_compiled_callout(counter: *mut u64) {
    if !counter.is_null() {
        // SAFETY: only diagnostic-enabled calls provide this pointer, and it
        // points to a counter owned by the suspended native invocation.
        unsafe {
            *counter = (*counter).saturating_add(1);
        }
    }
}

#[quench_macros::test_visible]
pub(super) fn native_entry_sample_due(entry_count: u64) -> bool {
    entry_count > 0 && entry_count.is_multiple_of(JIT_NATIVE_ENTRY_SAMPLE_INTERVAL)
}

#[quench_macros::test_visible]
pub(super) unsafe fn note_import_callout_target(
    counters: *const std::cell::Cell<u64>,
    counter_count: usize,
    function: u64,
) {
    let Ok(index) = usize::try_from(function) else {
        return;
    };
    if counters.is_null() || index >= counter_count {
        return;
    }
    // SAFETY: diagnostic contexts point at `counter_count` initialized Cells
    // owned by their CompiledProgram, which remains live across the callout.
    let counter = unsafe { &*counters.add(index) };
    counter.set(counter.get().saturating_add(1));
}

pub(super) fn refresh_memory_length(context: &mut CallContext, vm: &Vm) {
    if context.memory != Value::UNDEFINED
        && let Some((_, length)) = crate::compiled::lane_words::direct_memory(vm, context.memory)
    {
        context.memory_length = length as u64;
    }
}

/// Publishes the Wasm GC record range's base (`CallContext::wasm_gc_records`) after a callout that may
/// have reserved it: the base is fixed once reserved, so zero means the range is not yet made.
pub fn refresh_wasm_gc_records(context: &mut CallContext, vm: &Vm) {
    context.wasm_gc_records = vm
        .heap_reads()
        .wasm_gc_record_base()
        .map_or(0, |base| base as usize);
}

pub(super) fn finish_callout(
    context: &mut CallContext,
    called: Result<Result<(), JsError>, Box<dyn std::any::Any + Send>>,
) -> i64 {
    match called {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            context.raised = Some(Raised::Error(error));
            RAISED_STATUS
        }
        Err(panic) => {
            context.raised = Some(Raised::Panic(panic));
            RAISED_STATUS
        }
    }
}

/// Writes the callout's result `result` to `out`, or finishes its error (`finish_callout`).
///
/// # Safety
/// `context` is the live context of the callout's call, whose VM is suspended in it, and `out` is
/// the result word the call gives.
pub(super) unsafe fn write_result(
    context: &mut CallContext,
    out: *mut u64,
    result: Result<u64, JsError>,
) -> i64 {
    match result {
        Ok(bits) => {
            // SAFETY: the caller passes the result word of its call.
            unsafe { *out = bits };
            0
        }
        Err(error) => finish_callout(context, Ok(Err(error))),
    }
}

/// The VM of a callout's context. The compiled code that calls the callout suspends its VM in it.
///
/// # Safety
/// `context` is the live context of the call that runs the callout.
pub(super) unsafe fn vm_of<'a>(context: *const CallContext) -> &'a mut Vm {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    unsafe { &mut *(*context).head.vm.cast::<Vm>() }
}

/// Builds the validation error of a failed Wasm callout check, out of line.
#[cold]
#[inline(never)]
pub(super) fn wasm_callout_error(message: &'static str) -> JsError {
    JsError::validation(message.into())
}

/// Make imported call `function` for compiled code, as the interpreter's
/// `Call` does.
pub(super) unsafe extern "C" fn import_callout(
    context: *mut CallContext,
    function: u64,
    args: *const u64,
    out: *mut u64,
) -> i64 {
    // SAFETY: compiled code passes the context `run_compiled` made, whose
    // VM is suspended in that call.
    let context = unsafe { &mut *context };
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    let defined = vm
        .programs
        .wasm_signatures(context.program)
        .and_then(|signatures| signatures.defined_index(function as u32))
        .is_some();
    note_compiled_callout(if defined {
        context.known_callouts
    } else {
        context.import_callouts
    });
    if !defined {
        note_import_target(context, function);
    }
    let called = unsafe { call_import_guarded(vm, context, function, args, out) };
    refresh_memory_length(context, vm);
    refresh_wasm_gc_records(context, vm);
    finish_callout(context, called)
}

/// Notes the import `function` that a compiled call reaches, where its program counts those.
fn note_import_target(context: &CallContext, function: u64) {
    // SAFETY: this pointer is non-null only when the owning compiled
    // program enabled diagnostic counters for the full native call.
    if !context.import_callout_counts.is_null() {
        unsafe {
            note_import_callout_target(
                context.import_callout_counts,
                context.import_callout_count,
                function,
            );
        }
    }
}

/// Makes the VM's import call `function` for a compiled call, with no active context while the VM
/// runs, and catches a panic.
unsafe fn call_import_guarded(
    vm: &mut Vm,
    context: &CallContext,
    function: u64,
    args: *const u64,
    out: *mut u64,
) -> std::thread::Result<Result<(), JsError>> {
    let program = context.program;
    let env = context.env;
    let current_memory = context.memory;
    let memcpy_fast_path_hits = context.emscripten_memcpy_fast_path_hits;
    // The VM's own code runs outside compiled code: no guard fault is ours.
    outside_native(|| {
        // SAFETY: compiled code passes one word per parameter and a result
        // word.
        unsafe {
            vm.call_import(
                program,
                env,
                function as u32,
                current_memory,
                memcpy_fast_path_hits,
                args,
                out,
            )
        }
    })
}
