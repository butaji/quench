//! The engine's shims of the core's lane-run calls (`quench_runtime::vm::engine_calls`): the `Vm` methods that admit, view and run a lane.
#![allow(clippy::too_many_arguments)]
use super::*;
#[unsafe(no_mangle)]
fn quench_engine_vm_install_wasm_instance(
    this: &mut Vm,
    env: Value,
    program: ProgramId,
) -> Option<()> {
    <Vm as CompiledInstanceContextVm>::install_wasm_instance(this, env, program)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_install_wasm_instance =
    quench_engine_vm_install_wasm_instance;
#[unsafe(no_mangle)]
fn quench_engine_vm_bind_wasm_instance(
    this: &mut Vm,
    env: Value,
    program: ProgramId,
) -> Option<()> {
    <Vm as CompiledInstanceContextVm>::bind_wasm_instance(this, env, program)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_bind_wasm_instance =
    quench_engine_vm_bind_wasm_instance;
#[unsafe(no_mangle)]
fn quench_engine_vm_run_compiled(
    this: &mut Vm,
    program: ProgramId,
    env: Value,
    id: u32,
    args: &[Value],
) -> Option<Result<Value, JsError>> {
    <Vm as WasmOffersVm>::run_compiled(this, program, env, id, args)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_run_compiled =
    quench_engine_vm_run_compiled;
#[unsafe(no_mangle)]
fn quench_engine_vm_materialize_deferred_lane(this: &mut Vm) {
    <Vm as DispatchFastVm2>::materialize_deferred_lane(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_materialize_deferred_lane =
    quench_engine_vm_materialize_deferred_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_wasm_instance_address(
    this: &Vm,
    env: Value,
    program: ProgramId,
) -> Option<usize> {
    <Vm as CompiledInstanceContextVm>::wasm_instance_address(this, env, program)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_wasm_instance_address =
    quench_engine_vm_wasm_instance_address;
#[unsafe(no_mangle)]
fn quench_engine_vm_running_owner(this: &mut Vm) -> VarOwner {
    <Vm as DispatchFastWindowOwnerVm>::running_owner(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_running_owner =
    quench_engine_vm_running_owner;
#[unsafe(no_mangle)]
fn quench_engine_vm_offer_compiled(
    this: &mut Vm,
    caller: usize,
    id: u32,
) -> Option<std::rc::Rc<CompiledProgram>> {
    <Vm as WasmOffersVm>::offer_compiled(this, caller, id)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_offer_compiled =
    quench_engine_vm_offer_compiled;
#[unsafe(no_mangle)]
fn quench_engine_vm_run_offered(
    this: &mut Vm,
    compiled: std::rc::Rc<CompiledProgram>,
    caller: usize,
    id: u32,
    window: quench_runtime::bytecode::RegisterWindow,
) -> Option<Result<Value, JsError>> {
    <Vm as WasmOffersVm>::run_offered(this, compiled, caller, id, window)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_run_offered =
    quench_engine_vm_run_offered;
#[unsafe(no_mangle)]
fn quench_engine_vm_js_jit_compiled_call(
    this: &mut Vm,
    program: &ResidualProgram,
    arg1: (ProgramId, u32),
    returns: bool,
    arguments: &[Value],
) -> Option<Value> {
    <Vm as CompiledVm4>::js_jit_compiled_call(this, program, arg1, returns, arguments)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_js_jit_compiled_call =
    quench_engine_vm_js_jit_compiled_call;
#[unsafe(no_mangle)]
fn quench_engine_vm_admits_in_lane(this: &Vm, program: ProgramId, code: &ResidualProgram) -> bool {
    <Vm as DispatchFastVm2>::admits_in_lane(this, program, code)
}
#[unsafe(no_mangle)]
fn quench_engine_vm_may_run_in_lane(this: &Vm, program: ProgramId, code: &ResidualProgram) -> bool {
    <Vm as DispatchFastVm2>::may_run_in_lane(this, program, code)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_admits_in_lane =
    quench_engine_vm_admits_in_lane;
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_may_run_in_lane =
    quench_engine_vm_may_run_in_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_entry_lane_view(
    this: &Vm,
    program: ProgramId,
    function: u32,
) -> *const LaneView {
    <Vm as DispatchFastVm6>::entry_lane_view(this, program, function)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_entry_lane_view =
    quench_engine_vm_entry_lane_view;
#[unsafe(no_mangle)]
fn quench_engine_vm_hot_loop_lane_view(
    this: &Vm,
    program: ProgramId,
    function: u32,
) -> *const LaneView {
    <Vm as DispatchFastVm2>::hot_loop_lane_view(this, program, function)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_hot_loop_lane_view =
    quench_engine_vm_hot_loop_lane_view;
#[unsafe(no_mangle)]
unsafe fn quench_engine_vm_runs_call_in_lane(view: *const LaneView) -> bool {
    // SAFETY: the core passes the view its entry took (`runs_call_in_lane`).
    unsafe { <Vm as DispatchFastVm6>::runs_call_in_lane(view) }
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_runs_call_in_lane =
    quench_engine_vm_runs_call_in_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_tier_may_run(this: &Vm, tiers: &[crate::compiled::admission::Tier]) -> bool {
    <Vm as CompiledJsTierInline>::tier_may_run(this, tiers)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_tier_may_run =
    quench_engine_vm_tier_may_run;
#[unsafe(no_mangle)]
fn quench_engine_vm_view_any_in_lane(
    this: &Vm,
    program: ProgramId,
    function: u32,
) -> Option<*const LaneView> {
    <Vm as DispatchFastVm2>::view_any_in_lane(this, program, function)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_view_any_in_lane =
    quench_engine_vm_view_any_in_lane;
#[unsafe(no_mangle)]
unsafe fn quench_engine_vm_runs_in_lane(view: *const LaneView, pc: usize) -> bool {
    // SAFETY: the core passes the view its entry took (`runs_in_lane`).
    unsafe { <Vm as DispatchFastVm6>::runs_in_lane(view, pc) }
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_runs_in_lane =
    quench_engine_vm_runs_in_lane;
#[unsafe(no_mangle)]
unsafe fn quench_engine_vm_run_fast_lane(
    this: &mut Vm,
    code: &ResidualProgram,
    program: ProgramId,
    view: *const LaneView,
    frame: &mut usize,
    pc: usize,
    pending: &mut Vec<PendingGeneralCall>,
    executing: &mut quench_runtime::vm::dispatch_frame::ExecutingProgram,
    inline_calls: bool,
) -> usize {
    #[cfg(feature = "lane")]
    let run = <Vm as DispatchFastVm6>::run_fast_lane;
    // An execution-only build runs the image's body at the entry, not the records (`run_ahead_frame`).
    #[cfg(not(feature = "lane"))]
    let run = <Vm as crate::ahead_runner::AheadRunnerVm>::run_ahead_frame;
    // SAFETY: the core passes the view its entry took (`run_fast_lane`).
    unsafe {
        run(
            this,
            code,
            program,
            view,
            frame,
            pc,
            pending,
            executing,
            inline_calls,
        )
    }
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_run_fast_lane =
    quench_engine_vm_run_fast_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_js_tier_frame_entry(
    this: &mut Vm,
    program: &ResidualProgram,
    frame: usize,
) -> Option<usize> {
    <Vm as CompiledJsTierVm>::js_tier_frame_entry(this, program, frame)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_js_tier_frame_entry =
    quench_engine_vm_js_tier_frame_entry;
#[unsafe(no_mangle)]
fn quench_engine_vm_trap_result_error(
    this: &mut Vm,
    p: &ResidualProgram,
    pending: &PendingGeneralCall,
    frame: usize,
    value: Value,
) -> Option<(u32, JsError)> {
    <Vm as DispatchFastProxyTrapsVm>::trap_result_error(this, p, pending, frame, value)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_trap_result_error =
    quench_engine_vm_trap_result_error;
#[unsafe(no_mangle)]
fn quench_engine_vm_completed_call_value(
    this: &Vm,
    completion: &CallCompletion,
    caller: usize,
    destination: quench_runtime::bytecode::Register,
    value: Value,
) -> Value {
    <Vm as DispatchFastSettersVm>::completed_call_value(
        this,
        completion,
        caller,
        destination,
        value,
    )
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_completed_call_value =
    quench_engine_vm_completed_call_value;
#[unsafe(no_mangle)]
fn quench_engine_vm_record_native_execution_rejection(this: &mut Vm) {
    <Vm as CompiledJsTierVm>::record_native_execution_rejection(this)
}
const _:
    quench_runtime::vm::engine_calls::signatures::quench_engine_vm_record_native_execution_rejection =
    quench_engine_vm_record_native_execution_rejection;
#[unsafe(no_mangle)]
fn quench_engine_vm_runs_windows_in_lane(this: &Vm) -> bool {
    <Vm as DispatchFastVm2>::runs_windows_in_lane(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_runs_windows_in_lane =
    quench_engine_vm_runs_windows_in_lane;
#[unsafe(no_mangle)]
fn quench_engine_vm_wasm_table_step(
    this: &mut Vm,
    f: usize,
    i: WideInstruction,
) -> Result<(), JsError> {
    <Vm as CompiledWasmTableOpsStageVm>::wasm_table_step(this, f, i)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_wasm_table_step =
    quench_engine_vm_wasm_table_step;
#[unsafe(no_mangle)]
fn quench_engine_vm_lane_stack_sites(this: &mut Vm) -> Option<LaneSites> {
    <Vm as DispatchFastLaneStackTraceVm>::stack_sites_in_lane(this)
}
const _: quench_runtime::vm::engine_calls::signatures::quench_engine_vm_lane_stack_sites =
    quench_engine_vm_lane_stack_sites;
