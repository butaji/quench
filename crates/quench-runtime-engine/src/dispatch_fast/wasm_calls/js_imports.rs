//! A JavaScript-backed import a Wasm call activates as a call of its callee (`LaneCall::activate_import`): the
//! import's call facts (`JsImportPlan`, cached on the lane), its converted arguments, and the activation whose
//! return gives the Wasm caller its result.
use super::*;

/// The arguments' scalar kind of a JavaScript import's plan (`JS_IMPORT_I32`, `_F32`, `_F64`) as
/// the Wasm type it converts from.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn import_kind(kind: u8) -> quench_runtime::WasmType {
    match kind {
        JS_IMPORT_I32 => quench_runtime::WasmType::I32,
        JS_IMPORT_F32 => quench_runtime::WasmType::F32,
        _ => quench_runtime::WasmType::F64,
    }
}

/// The JavaScript arguments of an activated import: each window word converted by its kind
/// (`staged::wasm_activation::import_argument`). `None` where a word is of another
/// representation, which leaves for the general path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn import_arguments(
    vm: &Vm,
    window: &[Value],
    kinds: &[u8; JS_IMPORT_ARGUMENTS],
) -> Option<[Value; JS_IMPORT_ARGUMENTS]> {
    let mut args = [Value::UNDEFINED; JS_IMPORT_ARGUMENTS];
    for ((slot, &value), &kind) in args.iter_mut().zip(window).zip(kinds) {
        let ty = import_kind(kind);
        let word = match ty {
            quench_runtime::WasmType::I32 | quench_runtime::WasmType::F32 => {
                u64::from(value.as_int()? as u32)
            }
            _ => vm.decode_bits64(value)?,
        };
        *slot = Value::number(activation::import_argument(ty, word));
    }
    Some(args)
}

/// The memory binding a JavaScript import's return reads again: `Some(None)` for no memory, the
/// binding of the run's resolved view, or `None` for a view of another binding, which leaves.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn import_memory(cx: *mut LaneContext, memory: MemoryView) -> Option<Option<Value>> {
    let (binding, resolved) = unsafe { (*cx).resolved };
    if memory.bytes.is_null() {
        Some(None)
    } else if memory.bytes == resolved.bytes {
        Some(Some(binding))
    } else {
        None
    }
}

/// Whether a resolved target activates across programs as an import without bypassing a tier prologue.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn target_activates_import(
    cx: *mut LaneContext,
    vm: &Vm,
    target: &ScriptCallTarget,
    argc: u16,
) -> bool {
    // SAFETY: `cx` is the running lane's context and non-null `target.view` outlives its program.
    target.program() != unsafe { (*cx).program }
        && target.entry.activates_across()
        && !target.view.is_null()
        && !super::super::inlined_views::prologue_claimed(unsafe { &*target.view })
        && !target.forwards()
        && (argc <= target.params || target.drops_extra_arguments())
        && activation_room_in_lane(vm, target)
}

/// The cross-program target an import's activation enters, where the lane may activate it with
/// `argc` arguments: a JavaScript callee of another program that activates across.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn import_activation_target(
    cx: *mut LaneContext,
    vm: &mut Vm,
    callee: Value,
    argc: u16,
) -> Option<ScriptCallTarget> {
    if constructing_in_lane(vm, callee) {
        return None;
    }
    let target = match vm.cross_call_entry(callee) {
        // SAFETY: as `Vm::script_call_entry`; the entry is copied before anything resolves.
        Some(entry) => unsafe { *entry },
        None => vm.resolve_script_call_target(unsafe { &*(*cx).code }, callee)?,
    };
    target_activates_import(cx, vm, &target, argc).then_some(target)
}

/// The activation of the import `plan`'s callee with the window's arguments converted, where the lane may
/// activate it (`None`, before any effect, else): the Wasm caller's memory binding and the callee's
/// receiver are read first, so a declined activation changes nothing.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn js_import_entry(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    memory: MemoryView,
    plan: JsImportPlan,
    window: &[Value],
) -> Option<Resumed> {
    let vm = unsafe { vm(cx) };
    let args = import_arguments(vm, window, &plan.kinds)?;
    let memory_binding = import_memory(cx, memory)?;
    let argc = window.len() as u16;
    let target = import_activation_target(cx, vm, plan.callee, argc)?;
    let this = call_this_in_lane(vm, &target, Value::UNDEFINED)?;
    Some(push_import_activation(
        cx,
        r,
        ip,
        &target,
        &args,
        argc,
        this,
        memory_binding,
        plan.result,
    ))
}

/// The activation of a JavaScript import's callee, whose return gives the Wasm caller the result
/// (`Completion::ToWasm`): the callee's frame takes the converted arguments, its caller's
/// instance, memory and result type are kept for the return.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn push_import_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    target: &ScriptCallTarget,
    args: &[Value; JS_IMPORT_ARGUMENTS],
    argc: u16,
    this: Value,
    memory: Option<Value>,
    result: Option<quench_runtime::WasmType>,
) -> Resumed {
    let instance = unsafe { (*cx).instance };
    let (registers, start) = LanePlainEntry::<true, false>::new(cx, (r, ip), target, args.as_ptr(), (this, false))
        .enter(argc.min(target.params));
    let view = enter_import_return(cx, instance, memory, result);
    Resumed::At(registers, start, view)
}

/// The lane's state once an import's activation is entered for its Wasm caller: the activation completes
/// with the converted result (`Completion::ToWasm`), the lane runs script calls under the caller's
/// instance and memory. Returns the activation's view.
fn enter_import_return(
    cx: *mut LaneContext,
    instance: Value,
    memory: Option<Value>,
    result: Option<quench_runtime::WasmType>,
) -> Carried {
    let vm = unsafe { vm(cx) };
    vm.lane_stack.recomplete_top(Completion::ToWasm);
    vm.lane_stack
        .attach_payload(SidePayload::ToWasm(ToWasmCall {
            instance,
            memory,
            result,
        }));
    unsafe {
        (*cx).inline_calls = false;
        (*cx).instance = Value::DELETED;
        // The lane's admission mirrors the run's script calls (`set_hosts_script_calls_in_lane`).
        set_hosts_script_calls_in_lane(cx, true);
    }
    let view = Carried::script(cx);
    unsafe { (*cx).memory = view.memory };
    view
}

/// The call facts of the import `wrapper`, from the lane's cache of its last import, else
/// derived (`js_import_plan`) and cached.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn js_import_of(vm: &mut Vm, wrapper: Value) -> Option<JsImportPlan> {
    match vm.lane_stack.callees.js_import {
        Some(plan) if plan.wrapper == wrapper => Some(plan),
        _ => {
            let plan = js_import_plan(vm, wrapper)?;
            vm.lane_stack.callees.js_import = Some(plan);
            Some(plan)
        }
    }
}

/// The call facts of the import `wrapper` (`JsImportPlan`): `None` for any other callee, a
/// host-backed or memcpy import, or a signature past the scalars the activation converts.
#[inline(never)]
fn js_import_plan(vm: &Vm, wrapper: Value) -> Option<JsImportPlan> {
    let record = vm.function_record(wrapper)?;
    let (callee, capture, signature) = vm.host_import_js_target(wrapper)?;
    if capture.is_some() {
        return None;
    }
    let result = match signature.results.as_slice() {
        [] => None,
        [
            ty @ (quench_runtime::WasmType::I32
            | quench_runtime::WasmType::F32
            | quench_runtime::WasmType::F64),
        ] => Some(*ty),
        _ => return None,
    };
    if signature.params.len() > JS_IMPORT_ARGUMENTS {
        return None;
    }
    let mut kinds = [JS_IMPORT_I32; JS_IMPORT_ARGUMENTS];
    for (kind, ty) in kinds.iter_mut().zip(&signature.params) {
        *kind = match ty {
            quench_runtime::WasmType::I32 => JS_IMPORT_I32,
            quench_runtime::WasmType::F32 => JS_IMPORT_F32,
            quench_runtime::WasmType::F64 => JS_IMPORT_F64,
            _ => return None,
        };
    }
    Some(JsImportPlan {
        wrapper,
        realm: vm.record_realm(record),
        callee,
        argc: signature.params.len() as u8,
        kinds,
        result,
    })
}
