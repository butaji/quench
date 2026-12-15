//! The engine's definitions of the core's calls into it (`quench_runtime::vm::engine_calls`).
#[path = "engine_calls/lane_runs.rs"]
mod lane_runs;
use crate::engine_prelude::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::engine_types::CallContext;
use quench_runtime::vm::engine_types::*;

#[unsafe(no_mangle)]
fn quench_engine_vm_resolve_native_program(
    this: &mut Vm,
    name: &str,
    parts: &[&str],
) -> Result<Option<NativeJsProgram>, quench_runtime::NativeSourceError> {
    <Vm as NativeProgramVm>::resolve_native_program(this, name, parts)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_resolve_native_program =
    quench_engine_vm_resolve_native_program;
#[unsafe(no_mangle)]
fn quench_engine_vm_prepare_native_script(
    this: &mut Vm,
    native: NativeJsProgram,
) -> Result<quench_runtime::PreparedScript, JsError> {
    <Vm as NativeProgramVm>::prepare_native_script(this, native)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_prepare_native_script =
    quench_engine_vm_prepare_native_script;
#[unsafe(no_mangle)]
fn quench_engine_vm_attach_native_js(
    this: &mut Vm,
    id: ProgramId,
    code: &NativeJsCode,
) -> Result<(), String> {
    <Vm as NativeProgramVm>::attach_native_js(this, id, code)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_attach_native_js =
    quench_engine_vm_attach_native_js;
#[unsafe(no_mangle)]
fn quench_engine_vm_innermost_lane_state(this: &Vm) -> [Value; INNERMOST_STATE_LEN] {
    <Vm as DispatchFastLaneRootsVm>::innermost_lane_state(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_innermost_lane_state =
    quench_engine_vm_innermost_lane_state;
#[unsafe(no_mangle)]
fn quench_engine_vm_run_lane_job(
    this: &mut Vm,
    code: &ResidualProgram,
    job: JobRoot,
    frame: *const FrameRecord,
    resume: JobResume,
) -> Result<JobEnd, JobResume> {
    <Vm as DispatchFastLaneRootsVm>::run_lane_job(this, code, job, frame, resume)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_run_lane_job =
    quench_engine_vm_run_lane_job;
#[unsafe(no_mangle)]
fn quench_engine_vm_specialized_operations_enabled(this: &Vm, program: &ResidualProgram) -> bool {
    <Vm as DispatchFastVm2>::specialized_operations_enabled(this, program)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_specialized_operations_enabled =
    quench_engine_vm_specialized_operations_enabled;
#[unsafe(no_mangle)]
fn quench_engine_vm_call_stored_setter(
    this: &mut Vm,
    p: &ResidualProgram,
    site: u16,
    setter: Value,
    object: Value,
    value: Value,
) -> Result<Value, JsError> {
    <Vm as DispatchFastSettersVm>::call_stored_setter(this, p, site, setter, object, value)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_call_stored_setter =
    quench_engine_vm_call_stored_setter;
#[unsafe(no_mangle)]
fn quench_engine_vm_enter_with_scope(this: &mut Vm) {
    <Vm as DispatchFastWithScopesVm>::enter_with_scope(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_enter_with_scope =
    quench_engine_vm_enter_with_scope;
#[unsafe(no_mangle)]
fn quench_engine_vm_store_native_module_program(
    this: &mut Vm,
    native: NativeJsProgram,
) -> Result<ProgramId, JsError> {
    <Vm as NativeProgramVm>::store_native_module_program(this, native)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_store_native_module_program =
    quench_engine_vm_store_native_module_program;
#[unsafe(no_mangle)]
fn quench_engine_vm_kept_native_module_program(
    this: &mut Vm,
    module: &quench_runtime::ModuleSource,
) -> Result<Option<ProgramId>, JsError> {
    <Vm as NativeProgramVm>::kept_native_module_program(this, module)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_kept_native_module_program =
    quench_engine_vm_kept_native_module_program;
#[unsafe(no_mangle)]
fn quench_engine_vm_run_chained_lane_job(
    this: &mut Vm,
    code: &ResidualProgram,
    arg1: (JobRoot, *const FrameRecord),
    resume: JobResume,
    pending: &mut Vec<PendingGeneralCall>,
) -> Result<JobEnd, JobResume> {
    <Vm as DispatchFastLaneRootsVm>::run_chained_lane_job(this, code, arg1, resume, pending)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_run_chained_lane_job =
    quench_engine_vm_run_chained_lane_job;
#[cfg(feature = "lane")]
#[unsafe(no_mangle)]
fn quench_engine_vm_report_lane_plan(this: &mut Vm) {
    <Vm as DispatchFastVm3>::report_lane_plan(this)
}
// An execution-only build derives no lane view: there is no plan to report.
#[cfg(not(feature = "lane"))]
#[unsafe(no_mangle)]
fn quench_engine_vm_report_lane_plan(_this: &mut Vm) -> () {}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_report_lane_plan =
    quench_engine_vm_report_lane_plan;
#[unsafe(no_mangle)]
fn quench_engine_vm_rebind_lane_field_entries(this: &Vm) {
    <Vm as CompiledVm3>::rebind_lane_field_entries(this)
}
const _: quench_runtime::vm::layer_hooks::signatures::rebind_lane_field_entries =
    quench_engine_vm_rebind_lane_field_entries;
#[unsafe(no_mangle)]
fn quench_engine_vm_finish_lane_callback(this: &mut Vm, prepared: PreparedLaneCallback) {
    <Vm as DispatchFastVm7>::finish_lane_callback(this, prepared)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_finish_lane_callback =
    quench_engine_vm_finish_lane_callback;
#[unsafe(no_mangle)]
fn quench_engine_vm_call_prepared_lane(
    this: &mut Vm,
    prepared: &mut PreparedLaneCallback,
    args: &[Value],
) -> Option<Result<Value, JsError>> {
    <Vm as DispatchFastVm7>::call_prepared_lane(this, prepared, args)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_call_prepared_lane =
    quench_engine_vm_call_prepared_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_prepare_lane_callback(
    this: &mut Vm,
    callee: Value,
    receiver: Value,
) -> Option<PreparedLaneCallback> {
    <Vm as DispatchFastVm7>::prepare_lane_callback(this, callee, receiver)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_prepare_lane_callback =
    quench_engine_vm_prepare_lane_callback;
#[unsafe(no_mangle)]
fn quench_engine_vm_native_callback_in_lane(
    this: &mut Vm,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Result<Value, JsError>> {
    <Vm as DispatchFastVm6>::native_callback_in_lane(this, callee, receiver, args)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_native_callback_in_lane =
    quench_engine_vm_native_callback_in_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_callee_runs_beside_activations(this: &Vm, callee: Value) -> bool {
    <Vm as DispatchFastVm2>::callee_runs_beside_activations(this, callee)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_callee_runs_beside_activations =
    quench_engine_vm_callee_runs_beside_activations;
#[unsafe(no_mangle)]
fn quench_engine_vm_deferred_callback_in_lane(
    this: &mut Vm,
    callee: Value,
    receiver: Value,
    args: &[Value],
) -> Option<Result<Value, JsError>> {
    <Vm as DispatchFastVm6>::deferred_callback_in_lane(this, callee, receiver, args)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_deferred_callback_in_lane =
    quench_engine_vm_deferred_callback_in_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_execution_mode(this: &Vm) -> ExecutionMode {
    <Vm as CompiledJsTierVm>::execution_mode(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_execution_mode =
    quench_engine_vm_execution_mode;
#[unsafe(no_mangle)]
fn quench_engine_vm_load_ahead_images(this: &mut Vm, images: AheadImages) -> Result<(), String> {
    <Vm as CompiledAheadLanesVm>::load_ahead_images(this, images)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_load_ahead_images =
    quench_engine_vm_load_ahead_images;
#[unsafe(no_mangle)]
fn quench_engine_vm_set_execution_mode(this: &mut Vm, mode: ExecutionMode) {
    <Vm as CompiledJsTierVm>::set_execution_mode(this, mode)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_set_execution_mode =
    quench_engine_vm_set_execution_mode;
#[unsafe(no_mangle)]
fn quench_engine_vm_enable_lane_methods(this: &mut Vm) {
    <Vm as CompiledJsTierVm>::enable_lane_methods(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_enable_lane_methods =
    quench_engine_vm_enable_lane_methods;
#[unsafe(no_mangle)]
fn quench_engine_vm_compile_wasm_eagerly(this: &mut Vm) {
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
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_compile_wasm_eagerly =
    quench_engine_vm_compile_wasm_eagerly;
#[unsafe(no_mangle)]
fn quench_engine_vm_native_execution_rejections(this: &Vm) -> u64 {
    <Vm as CompiledJsTierVm>::native_execution_rejections(this)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_native_execution_rejections =
    quench_engine_vm_native_execution_rejections;
#[unsafe(no_mangle)]
fn quench_engine_vm_set_native_program_resolver_boxed(
    this: &mut Vm,
    resolver: Box<NativeProgramResolver>,
) {
    <Vm as NativeProgramVm>::set_native_program_resolver_boxed(this, resolver)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_set_native_program_resolver_boxed =
    quench_engine_vm_set_native_program_resolver_boxed;
#[unsafe(no_mangle)]
fn quench_engine_vm_execute_native_program(
    this: &mut Vm,
    native: &NativeJsProgram,
    drain_jobs: bool,
) -> Result<Value, JsError> {
    <Vm as NativeProgramVm>::execute_native_program(this, native, drain_jobs)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_execute_native_program =
    quench_engine_vm_execute_native_program;
#[unsafe(no_mangle)]
fn quench_engine_vm_execute_native_after_scripts(
    this: &mut Vm,
    scripts: &[NativeJsProgram],
    native: &NativeJsProgram,
) -> Result<Value, JsError> {
    <Vm as NativeProgramVm>::execute_native_after_scripts(this, scripts, native)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_execute_native_after_scripts =
    quench_engine_vm_execute_native_after_scripts;
#[unsafe(no_mangle)]
fn quench_engine_vm_execute_native_module_graph(
    this: &mut Vm,
    scripts: &[NativeJsProgram],
    modules: &[NativeJsProgram],
    native: &NativeJsProgram,
) -> Result<Value, JsError> {
    <Vm as NativeProgramVm>::execute_native_module_graph(this, scripts, modules, native)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_execute_native_module_graph =
    quench_engine_vm_execute_native_module_graph;
#[unsafe(no_mangle)]
fn quench_engine_fn_flush_retired_writers() {
    crate::compiled::code_heap::retire::flush()
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_flush_retired_writers =
    quench_engine_fn_flush_retired_writers;
#[unsafe(no_mangle)]
fn quench_engine_fn_direct_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)> {
    crate::dispatch_fast::direct_memory(vm, binding)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_direct_memory =
    quench_engine_fn_direct_memory;
#[unsafe(no_mangle)]
fn quench_engine_fn_in_place_in_loop(native: Native) -> bool {
    crate::dispatch_fast::in_place_in_loop(native)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_in_place_in_loop =
    quench_engine_fn_in_place_in_loop;
#[unsafe(no_mangle)]
fn quench_engine_fn_note_int_speculation_retired() -> bool {
    crate::dispatch_fast::int_kinds::note_retired()
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_fn_note_int_speculation_retired =
    quench_engine_fn_note_int_speculation_retired;
#[unsafe(no_mangle)]
fn quench_engine_fn_retire_running_lane_context() {
    crate::dispatch_fast::retire_running_lane_context()
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_fn_retire_running_lane_context =
    quench_engine_fn_retire_running_lane_context;
#[unsafe(no_mangle)]
fn quench_engine_fn_retire_read_memos(memos: &mut Vec<quench_runtime::vm::engine_types::ReadMemo>) {
    crate::dispatch_fast::retire_read_memos(memos)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_retire_read_memos = quench_engine_fn_retire_read_memos;
#[unsafe(no_mangle)]
fn quench_engine_fn_retire_linked_calls(calls: &mut Vec<quench_runtime::vm::engine_types::LinkedCall>) {
    crate::dispatch_fast::retire_linked_calls(calls)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_retire_linked_calls =
    quench_engine_fn_retire_linked_calls;
#[unsafe(no_mangle)]
fn quench_engine_fn_names_dead_callee(
    inlined: &[InlinedCall],
    direct: &[DirectCallee],
    live: &dyn Fn(Value) -> bool,
) -> bool {
    crate::compiled::direct_callee::names_dead_callee(inlined, direct, live)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_names_dead_callee =
    quench_engine_fn_names_dead_callee;
#[unsafe(no_mangle)]
fn quench_engine_fn_jit_wasm_selective_enabled() -> bool {
    crate::compiled::jit_wasm_selective_enabled()
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_jit_wasm_selective_enabled =
    quench_engine_fn_jit_wasm_selective_enabled;
fn quench_engine_fn_candidate_rejection_reason(
    program: &ResidualProgram,
    function_id: u32,
) -> &'static str {
    crate::js_compiled::candidate_rejection_reason(program, function_id)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_candidate_rejection_reason =
    quench_engine_fn_candidate_rejection_reason;
#[unsafe(no_mangle)]
fn quench_engine_fn_settle_name_record(view: &LaneView, pc: usize, op: Op, lands: bool) {
    crate::dispatch_fast::name_probe::settle_name_record(view, pc, op, lands)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_settle_name_record =
    quench_engine_fn_settle_name_record;
#[unsafe(no_mangle)]
fn quench_engine_fn_native_js_lane_helpers() -> *const () {
    crate::compiled::native_js_lane_helpers()
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_native_js_lane_helpers =
    quench_engine_fn_native_js_lane_helpers;
#[unsafe(no_mangle)]
fn quench_engine_fn_native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry> {
    crate::compiled::native_js_operation_entry_for(opcode)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_fn_native_js_operation_entry_for =
    quench_engine_fn_native_js_operation_entry_for;
#[unsafe(no_mangle)]
fn quench_engine_fn_release_compile_context() {
    quench_emit::jit_backend::release_compile_context()
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_release_compile_context =
    quench_engine_fn_release_compile_context;

#[unsafe(no_mangle)]
fn quench_engine_vm_nested_lane_run(
    this: &mut Vm,
    innermost: [Value; 2],
    run: &mut dyn FnMut(&mut Vm),
) {
    <Vm as crate::engine_prelude::DispatchFastLaneRootsVm>::nested_lane_run(this, innermost, |vm| {
        run(vm)
    })
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_nested_lane_run =
    quench_engine_vm_nested_lane_run;
#[unsafe(no_mangle)]
fn quench_engine_vm_restore_native_snapshot(
    this: &mut Vm,
    bytes: quench_runtime::KeptBytes,
    native: &NativeJsProgram,
    read_host: Box<
        dyn FnOnce(&mut dyn Host, &mut quench_runtime::snapshot::Reader<'_>) -> quench_runtime::snapshot::SnapshotResult<()>
            + '_,
    >,
) -> Result<(), JsError> {
    <Vm as crate::engine_prelude::NativeProgramVm>::restore_native_snapshot(
        this, bytes, native, read_host,
    )
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_restore_native_snapshot =
    quench_engine_vm_restore_native_snapshot;
#[unsafe(no_mangle)]
fn quench_engine_fn_define_lane_helper_symbols() {
    crate::compiled::define_lane_helper_symbols()
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_define_lane_helper_symbols =
    quench_engine_fn_define_lane_helper_symbols;
#[cfg(feature = "native-execution")]
#[unsafe(no_mangle)]
unsafe fn quench_engine_fn_js_semantic_callout_single(
    operation: Option<StaticJsOperation>,
    context: *mut CallContext,
    function: u64,
    arguments: *const u64,
    result: *mut u64,
) -> i64 {
    // SAFETY: forwarded from `native_js_operation_entry`'s contract.
    unsafe {
        crate::compiled::js_semantic_callout_with(operation, context, function, arguments, result)
    }
}
#[cfg(feature = "native-execution")]
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_fn_js_semantic_callout_single =
    quench_engine_fn_js_semantic_callout_single;
