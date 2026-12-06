//! Admission of callees for frameless calls: a callee's function is admitted once per
//! collection epoch, and each closure of it takes the function's admission with its own
//! captures.
use super::super::admission::{CalleeUse, Refusal, admit_callee, refuse};
use super::super::{JsStepDispatch, ResidualProgram, Vm};
use super::{CACHE_ENTRIES, CallEntry, META_PARAMS, META_REGISTERS, THIS_NONE, THIS_RECEIVER};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::Value;

/// Admits `callee` for frameless calls from the payload's program and caches it: its
/// entry's address, or 0 where it is declined. Admitted are plain user functions of
/// the running program (`CallPlan::in_loop`) whose whole state is their registers
/// (`CallPlan::registers_only`), whose body has a linked native entry.
///
/// # Safety
/// As `general_user_call`.
pub(crate) unsafe extern "C" fn general_frameless_admit(
    vm: u64,
    residual: u64,
    payload: u64,
    callee: Value,
) -> u64 {
    // SAFETY: as the caller promises; admission reads the heap and allocates nothing.
    let (vm, program, dispatch) = unsafe {
        (
            &mut *(vm as *mut Vm),
            &*(residual as *const ResidualProgram),
            &*(payload as *const JsStepDispatch),
        )
    };
    admit(vm, program, dispatch, callee).map_or(0, |entry| entry as u64)
}

fn admit(
    vm: &mut Vm,
    program: &ResidualProgram,
    dispatch: &JsStepDispatch,
    callee: Value,
) -> Option<*const CallEntry> {
    let entry = match vm
        .same_realm_user_target(callee)
        .and_then(|target| admitted_function(vm, program, dispatch, target))
    {
        Some(entry) => entry,
        None => admit_function(vm, program, dispatch, callee)?,
    };
    let entry = CallEntry {
        callee: callee.to_bits(),
        ..entry
    };
    let slot = (callee.to_bits() as usize) & (CACHE_ENTRIES - 1);
    let cache = vm.lanes.frameless.cache_mut();
    cache[slot] = entry;
    Some(&cache[slot])
}

/// The admission of a fresh closure of a function admitted in this epoch: the function's,
/// with the closure's captures where its environment differs.
fn admitted_function(
    vm: &mut Vm,
    program: &ResidualProgram,
    dispatch: &JsStepDispatch,
    (owner, function, env): (quench_runtime::vm::ProgramId, u32, Value),
) -> Option<CallEntry> {
    let &(admitted, admitted_env, entry) = vm.lanes.frameless.functions.get(function as usize)?;
    if admitted != owner.raw()
        || owner != dispatch.program_id
        || entry.code == 0
        || entry.epoch != vm.program_state.cache_epochs.gc
    {
        return None;
    }
    Some(if env == admitted_env {
        entry
    } else {
        captures(vm, program, owner, env, entry)
    })
}

/// `entry` with the dense capture slots of a closure environment `env`, and whether they take
/// direct writes.
fn captures(
    vm: &mut Vm,
    program: &ResidualProgram,
    owner: quench_runtime::vm::ProgramId,
    env: Value,
    entry: CallEntry,
) -> CallEntry {
    let capture = vm.target_capture(program, owner, env);
    // SAFETY: a live environment's dense slots stay in place through this collection epoch.
    let (view, stores) = unsafe { super::super::dispatch_fast::capture_view(capture) };
    let (values, len) = view.unwrap_or((std::ptr::null(), 0));
    CallEntry {
        capture_values: values as u64,
        capture_len: len as u64,
        capture_stores: u64::from(stores),
        ..entry
    }
}

/// Admits `callee`'s function for frameless calls (`general_frameless_admit`) and records it
/// for its later closures.
fn admit_function(
    vm: &mut Vm,
    program: &ResidualProgram,
    dispatch: &JsStepDispatch,
    callee: Value,
) -> Option<CallEntry> {
    let (owner, function, env) = vm.in_loop_call_target(program, callee)?;
    if owner != dispatch.program_id {
        refuse(vm, Refusal::CalleeNotEligible);
        return None;
    }
    let body = program.function_get(function as usize)?;
    admit_callee(program, body, CalleeUse::Frameless).ok()?;
    let epoch = vm.program_state.cache_epochs.gc;
    let Some(code) = native_entry(vm, owner, function) else {
        refuse(vm, Refusal::CalleeNotEligible);
        return None;
    };
    let base = function_entry(vm, body, epoch, code, function);
    let entry = captures(vm, program, owner, env, base);
    remember_function(vm, owner, function, env, entry);
    Some(entry)
}

/// The frameless entry of `body` (function index `function`) before its closure's captures:
/// its receiver is the lexical `this` of arrows, the receiver of strict code, else the global object.
fn function_entry(
    vm: &Vm,
    body: &quench_runtime::bytecode::Function,
    epoch: u64,
    code: usize,
    function: u32,
) -> CallEntry {
    let this = if body.is_arrow {
        THIS_NONE
    } else if body.strict {
        THIS_RECEIVER
    } else {
        vm.core.realm.globals.to_bits()
    };
    CallEntry {
        epoch,
        code: code as u64,
        meta: u64::from(function)
            | (u64::from(body.registers) << META_REGISTERS)
            | (u64::from(body.params) << META_PARAMS),
        this,
        constructs: u64::from(Vm::inline_constructible(body)),
        ..CallEntry::default()
    }
}

/// Records the admission of `function` of `owner` under closure environment `env` for later closures.
fn remember_function(
    vm: &mut Vm,
    owner: quench_runtime::vm::ProgramId,
    function: u32,
    env: Value,
    entry: CallEntry,
) {
    let index = function as usize;
    let functions = &mut vm.lanes.frameless.functions;
    if functions.len() <= index {
        functions.resize(index + 1, (0, Value::UNDEFINED, CallEntry::default()));
    }
    functions[index] = (owner.raw(), env, entry);
}

/// No program has a native entry of the native-graph ABI: an image's functions run their bodies on
/// the lane runner (`Vm::install_ahead_body`).
fn native_entry(_: &Vm, _: quench_runtime::vm::ProgramId, _: u32) -> Option<usize> {
    None
}
