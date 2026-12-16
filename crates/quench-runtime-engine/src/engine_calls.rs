//! The engine's definitions of the core's calls into it (`quench_runtime::vm::engine_calls`).
/// One engine shim: the `#[unsafe(no_mangle)]` definition the core links to, forwarding to `body`,
/// and the check that it has the core's declared signature (`signatures`, in scope at each use).
macro_rules! engine_shim {
    ($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $body:expr) => {
        #[unsafe(no_mangle)]
        fn $name($($arg: $ty),*) -> $ret {
            $body
        }
        const _: signatures::$name = $name;
    };
    (unsafe $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $body:expr) => {
        #[unsafe(no_mangle)]
        unsafe fn $name($($arg: $ty),*) -> $ret {
            $body
        }
        const _: signatures::$name = $name;
    };
}

pub(crate) use engine_shim;

use quench_runtime::vm::engine_calls::signatures;
#[path = "engine_calls/lane_runs.rs"]
mod lane_runs;
use crate::engine_prelude::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::engine_types::CallContext;
use quench_runtime::vm::engine_types::*;

engine_shim!(quench_engine_vm_resolve_native_program(this: &mut Vm, name: &str, parts: &[&str]) -> Result<Option<NativeJsProgram>, quench_runtime::NativeSourceError> => <Vm as NativeProgramVm>::resolve_native_program(this, name, parts));
engine_shim!(quench_engine_vm_prepare_native_script(this: &mut Vm, native: NativeJsProgram) -> Result<quench_runtime::PreparedScript, JsError> => <Vm as NativeProgramVm>::prepare_native_script(this, native));
engine_shim!(quench_engine_vm_attach_native_js(this: &mut Vm, id: ProgramId, code: &NativeJsCode) -> Result<(), String> => <Vm as NativeProgramVm>::attach_native_js(this, id, code));
engine_shim!(quench_engine_vm_innermost_lane_state(this: &Vm) -> [Value; INNERMOST_STATE_LEN] => <Vm as DispatchFastLaneRootsVm>::innermost_lane_state(this));
engine_shim!(quench_engine_vm_run_lane_job(this: &mut Vm, code: &ResidualProgram, job: JobRoot, frame: *const FrameRecord, resume: JobResume) -> Result<JobEnd, JobResume> => <Vm as DispatchFastLaneRootsVm>::run_lane_job(this, code, job, frame, resume));
engine_shim!(quench_engine_vm_specialized_operations_enabled(this: &Vm, program: &ResidualProgram) -> bool => <Vm as DispatchFastVm2>::specialized_operations_enabled(this, program));
engine_shim!(quench_engine_vm_call_stored_setter(this: &mut Vm, p: &ResidualProgram, site: u16, setter: Value, object: Value, value: Value) -> Result<Value, JsError> => <Vm as DispatchFastSettersVm>::call_stored_setter(this, p, site, setter, object, value));
engine_shim!(quench_engine_vm_enter_with_scope(this: &mut Vm) -> () => <Vm as DispatchFastWithScopesVm>::enter_with_scope(this));
engine_shim!(quench_engine_vm_store_native_module_program(this: &mut Vm, native: NativeJsProgram) -> Result<ProgramId, JsError> => <Vm as NativeProgramVm>::store_native_module_program(this, native));
engine_shim!(quench_engine_vm_kept_native_module_program(this: &mut Vm, module: &quench_runtime::ModuleSource) -> Result<Option<ProgramId>, JsError> => <Vm as NativeProgramVm>::kept_native_module_program(this, module));
engine_shim!(quench_engine_vm_run_chained_lane_job(this: &mut Vm, code: &ResidualProgram, arg1: (JobRoot, *const FrameRecord), resume: JobResume, pending: &mut Vec<PendingGeneralCall>) -> Result<JobEnd, JobResume> => <Vm as DispatchFastLaneRootsVm>::run_chained_lane_job(this, code, arg1, resume, pending));
#[cfg(feature = "lane")]
engine_shim!(quench_engine_vm_report_lane_plan(this: &mut Vm) -> () => <Vm as DispatchFastVm3>::report_lane_plan(this));
// An execution-only build derives no lane view: there is no plan to report.
#[cfg(not(feature = "lane"))]
engine_shim!(quench_engine_vm_report_lane_plan(_this: &mut Vm) -> () => ());
#[unsafe(no_mangle)]
fn quench_engine_vm_rebind_lane_field_entries(this: &Vm) {
    <Vm as CompiledVm3>::rebind_lane_field_entries(this)
}
const _: quench_runtime::vm::layer_hooks::signatures::rebind_lane_field_entries =
    quench_engine_vm_rebind_lane_field_entries;
engine_shim!(quench_engine_vm_finish_lane_callback(this: &mut Vm, prepared: PreparedLaneCallback) -> () => <Vm as DispatchFastVm7>::finish_lane_callback(this, prepared));
engine_shim!(quench_engine_vm_call_prepared_lane(this: &mut Vm, prepared: &mut PreparedLaneCallback, args: &[Value]) -> Option<Result<Value, JsError>> => <Vm as DispatchFastVm7>::call_prepared_lane(this, prepared, args));
engine_shim!(quench_engine_vm_prepare_lane_callback(this: &mut Vm, callee: Value, receiver: Value) -> Option<PreparedLaneCallback> => <Vm as DispatchFastVm7>::prepare_lane_callback(this, callee, receiver));
engine_shim!(quench_engine_vm_native_callback_in_lane(this: &mut Vm, callee: Value, receiver: Value, args: &[Value]) -> Option<Result<Value, JsError>> => <Vm as DispatchFastVm6>::native_callback_in_lane(this, callee, receiver, args));
engine_shim!(quench_engine_vm_callee_runs_beside_activations(this: &Vm, callee: Value) -> bool => <Vm as DispatchFastVm2>::callee_runs_beside_activations(this, callee));
engine_shim!(quench_engine_vm_deferred_callback_in_lane(this: &mut Vm, callee: Value, receiver: Value, args: &[Value]) -> Option<Result<Value, JsError>> => <Vm as DispatchFastVm6>::deferred_callback_in_lane(this, callee, receiver, args));
engine_shim!(quench_engine_vm_execution_mode(this: &Vm) -> ExecutionMode => <Vm as CompiledJsTierVm>::execution_mode(this));
engine_shim!(quench_engine_vm_load_ahead_images(this: &mut Vm, images: AheadImages) -> Result<(), String> => <Vm as CompiledAheadLanesVm>::load_ahead_images(this, images));
engine_shim!(quench_engine_vm_set_execution_mode(this: &mut Vm, mode: ExecutionMode) -> () => <Vm as CompiledJsTierVm>::set_execution_mode(this, mode));
engine_shim!(quench_engine_vm_enable_lane_methods(this: &mut Vm) -> () => <Vm as CompiledJsTierVm>::enable_lane_methods(this));
engine_shim!(quench_engine_vm_compile_wasm_eagerly(this: &mut Vm) -> () => {
    use crate::compiled::admission::{UnitFacts, UnitKind, UnitRequest, specialize};
    let facts = UnitFacts {
        wasm_first_entry: <Vm as WasmDriverVm>::wasm_compile_at_first_entry(this),
        ..UnitFacts::default()
    };
    if let Some(unit) = specialize(UnitRequest {
        kind: UnitKind::WasmEager,
        facts,
    })
    .compiled()
    {
        <Vm as WasmDriverVm>::compile_wasm_eagerly(this, unit)
    }
});
engine_shim!(quench_engine_vm_native_execution_rejections(this: &Vm) -> u64 => <Vm as CompiledJsTierVm>::native_execution_rejections(this));
engine_shim!(quench_engine_vm_set_native_program_resolver_boxed(this: &mut Vm, resolver: Box<NativeProgramResolver>) -> () => <Vm as NativeProgramVm>::set_native_program_resolver_boxed(this, resolver));
engine_shim!(quench_engine_vm_execute_native_program(this: &mut Vm, native: &NativeJsProgram, drain_jobs: bool) -> Result<Value, JsError> => <Vm as NativeProgramVm>::execute_native_program(this, native, drain_jobs));
engine_shim!(quench_engine_vm_execute_native_after_scripts(this: &mut Vm, scripts: &[NativeJsProgram], native: &NativeJsProgram) -> Result<Value, JsError> => <Vm as NativeProgramVm>::execute_native_after_scripts(this, scripts, native));
engine_shim!(quench_engine_vm_execute_native_module_graph(this: &mut Vm, scripts: &[NativeJsProgram], modules: &[NativeJsProgram], native: &NativeJsProgram) -> Result<Value, JsError> => <Vm as NativeProgramVm>::execute_native_module_graph(this, scripts, modules, native));
engine_shim!(quench_engine_fn_flush_retired_writers() -> () => crate::compiled::code_heap::retire::flush());
engine_shim!(quench_engine_fn_direct_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)> => crate::dispatch_fast::direct_memory(vm, binding));
engine_shim!(quench_engine_fn_in_place_in_loop(native: Native) -> bool => crate::dispatch_fast::in_place_in_loop(native));
engine_shim!(quench_engine_fn_note_int_speculation_retired() -> bool => crate::dispatch_fast::int_kinds::note_retired());
engine_shim!(quench_engine_fn_retire_running_lane_context() -> () => crate::dispatch_fast::retire_running_lane_context());
engine_shim!(quench_engine_fn_retire_resolved_calls(calls: &mut ResolvedCalls) -> () => {
    crate::dispatch_fast::retire_requickens(&mut calls.read_memos);
    crate::dispatch_fast::retire_requickens(&mut calls.linked_calls);
});
engine_shim!(quench_engine_fn_names_dead_callee(inlined: &[InlinedCall], direct: &[DirectCallee], live: &dyn Fn(Value) -> bool) -> bool => crate::compiled::direct_callee::names_dead_callee(inlined, direct, live));
engine_shim!(quench_engine_fn_settle_name_record(view: &LaneView, pc: usize, op: Op, lands: bool) -> () => crate::dispatch_fast::name_probe::settle_name_record(view, pc, op, lands));
engine_shim!(quench_engine_fn_native_js_lane_helpers() -> *const () => crate::compiled::native_js_lane_helpers());
engine_shim!(quench_engine_fn_native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry> => crate::compiled::native_js_operation_entry_for(opcode));
engine_shim!(quench_engine_fn_release_compile_context() -> () => quench_emit::jit_backend::release_compile_context());

engine_shim!(quench_engine_vm_nested_lane_run(this: &mut Vm, innermost: [Value; 2], run: &mut dyn FnMut(&mut Vm)) -> () => {
    <Vm as crate::engine_prelude::DispatchFastLaneRootsVm>::nested_lane_run(this, innermost, |vm| {
        run(vm)
    })
});
engine_shim!(quench_engine_vm_restore_native_snapshot(this: &mut Vm, bytes: quench_runtime::KeptBytes, native: &NativeJsProgram, read_host: Box< dyn FnOnce(&mut dyn Host, &mut quench_runtime::snapshot::Reader<'_>) -> quench_runtime::snapshot::SnapshotResult<()> + '_, >) -> Result<(), JsError> => {
    <Vm as crate::engine_prelude::NativeProgramVm>::restore_native_snapshot(
        this, bytes, native, read_host,
    )
});
engine_shim!(quench_engine_fn_define_lane_helper_symbols() -> () => crate::compiled::define_lane_helper_symbols());
#[cfg(feature = "native-execution")]
engine_shim!(unsafe quench_engine_fn_js_semantic_callout_single(operation: Option<StaticJsOperation>, context: *mut CallContext, function: u64, arguments: *const u64, result: *mut u64) -> i64 => {
    // SAFETY: forwarded from `native_js_operation_entry`'s contract.
    unsafe {
        crate::compiled::js_semantic_callout_with(operation, context, function, arguments, result)
    }
});
engine_shim!(quench_engine_fault_handler_prepare(signal: i32) -> () => <NativeFaultHandler as crate::api::NativeFaultHandlerOps1>::prepare(signal));
engine_shim!(unsafe quench_engine_fault_handler_resume(signal: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) -> bool => unsafe {
    <NativeFaultHandler as crate::api::NativeFaultHandlerOps1>::resume(signal, info, context)
});
