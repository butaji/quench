//! JavaScript semantic callouts: the native entry a compiled JS body calls for an operation it
//! does not lower, and the step loop that runs it in the shared VM.

use super::*;

#[cfg(feature = "native-execution")]
#[path = "js_semantic_callouts/chain.rs"]
mod chain;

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
        // SAFETY: forwarded from this callout's contract.
        unsafe {
            chain::run_callout::<SINGLE_OPERATION>(
                operation.as_ref(),
                context_ref,
                function,
                arguments,
                &entered_from,
            )
        }
    }));
    // SAFETY: the context's VM outlives the callout.
    unsafe { leave_callout(context_ref, &entered_from, &called, active) };
    // SAFETY: the callout's context and result word are live, as this callout's contract makes them.
    unsafe { settle_callout::<SINGLE_OPERATION>(called, context_ref, function, result) }
}

/// Leaves the callout: the active native context is restored, then the program the activation
/// entered from, unless the callout pushed a frame (that frame runs in the program its push made active).
///
/// # Safety
/// The context's VM is live.
unsafe fn leave_callout(
    context: &CallContext,
    entered_from: &std::cell::Cell<Option<ProgramId>>,
    called: &std::thread::Result<Result<JsCalloutStep, JsError>>,
    active: *mut CallContext,
) {
    ACTIVE_CONTEXT.with(|current| current.set(active));
    if let Some(previous) = entered_from.get().filter(|_| !pushed_a_frame(called)) {
        // SAFETY: as the caller promises.
        unsafe { &mut *context.vm.cast::<Vm>() }.set_active_program(previous);
    }
}

/// The result word and status a callout that ran as `called` reports to its native caller.
///
/// # Safety
/// `context` is the callout's live context, and `result` is a writable result word.
unsafe fn settle_callout<const SINGLE_OPERATION: bool>(
    called: std::thread::Result<Result<JsCalloutStep, JsError>>,
    context: &mut CallContext,
    function: u64,
    result: *mut u64,
) -> i64 {
    match called {
        Ok(Ok(JsCalloutStep::Continue(next))) => {
            // SAFETY: generated code supplies a valid result word.
            unsafe { result.write(next as u64) };
            0
        }
        Ok(Ok(JsCalloutStep::Stop(step))) => {
            // SAFETY: the adapter payload is unique to this native entry.
            unsafe { stopped::<SINGLE_OPERATION>(context, step, result) }
        }
        Ok(Err(error)) => {
            let pc = usize::try_from(function).unwrap_or(0);
            let step = JsNativeStep {
                instruction_pc: pc,
                next_pc: pc.saturating_add(1),
                result: Err(error),
            };
            // SAFETY: as above.
            unsafe { stopped::<SINGLE_OPERATION>(context, step, result) }
        }
        Err(panic) => {
            context.raised = Some(Raised::Panic(panic));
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
