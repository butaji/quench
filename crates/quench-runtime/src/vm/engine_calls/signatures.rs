//! The type of each engine entry, which its definition is checked against.
use super::*;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_nested_lane_run = fn(&mut Vm, [Value; 2], &mut dyn FnMut(&mut Vm));
#[allow(non_camel_case_types)]
pub type quench_engine_vm_restore_native_snapshot = for<'a> fn(
    &mut Vm,
    crate::KeptBytes,
    &NativeJsProgram,
    Box<dyn FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String> + 'a>,
) -> Result<(), JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_define_lane_helper_symbols = fn();
#[cfg(feature = "native-execution")]
#[allow(non_camel_case_types)]
pub type quench_engine_fn_js_semantic_callout_single =
    unsafe fn(Option<StaticJsOperation>, *mut CallContext, u64, *const u64, *mut u64) -> i64;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_install_wasm_instance = fn(&mut Vm, Value, ProgramId) -> Option<()>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_bind_wasm_instance = fn(&mut Vm, Value, ProgramId) -> Option<()>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_run_compiled =
    fn(&mut Vm, ProgramId, Value, u32, &[Value]) -> Option<Result<Value, JsError>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_materialize_deferred_lane = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_wasm_instance_address = fn(&Vm, Value, ProgramId) -> Option<usize>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_running_owner = fn(&mut Vm) -> VarOwner;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_offer_compiled =
    fn(&mut Vm, usize, u32) -> Option<std::rc::Rc<CompiledProgram>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_run_offered = fn(
    &mut Vm,
    std::rc::Rc<CompiledProgram>,
    usize,
    u32,
    crate::bytecode::RegisterWindow,
) -> Option<Result<Value, JsError>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_js_jit_compiled_call =
    fn(&mut Vm, &ResidualProgram, (ProgramId, u32), bool, &[Value]) -> Option<Value>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_admits_in_lane = fn(&Vm, ProgramId, &ResidualProgram) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_may_run_in_lane = fn(&Vm, ProgramId, &ResidualProgram) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_entry_lane_view = fn(&Vm, ProgramId, u32) -> *const LaneView;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_hot_loop_lane_view = fn(&Vm, ProgramId, u32) -> *const LaneView;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_runs_call_in_lane = unsafe fn(*const LaneView) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_tier_may_run = fn(&Vm, &[crate::jit_mode::Tier]) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_view_any_in_lane = fn(&Vm, ProgramId, u32) -> Option<*const LaneView>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_runs_in_lane = unsafe fn(*const LaneView, usize) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_run_fast_lane = unsafe fn(
    &mut Vm,
    &ResidualProgram,
    ProgramId,
    *const LaneView,
    &mut usize,
    usize,
    &mut Vec<PendingGeneralCall>,
    &mut crate::vm::dispatch_frame::ExecutingProgram,
    bool,
) -> usize;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_js_tier_frame_entry =
    fn(&mut Vm, &ResidualProgram, usize) -> Option<usize>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_trap_result_error =
    fn(&mut Vm, &ResidualProgram, &PendingGeneralCall, usize, Value) -> Option<(u32, JsError)>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_completed_call_value =
    fn(&Vm, &CallCompletion, usize, crate::bytecode::Register, Value) -> Value;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_record_native_execution_rejection = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_runs_windows_in_lane = fn(&Vm) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_wasm_table_step =
    fn(&mut Vm, usize, WideInstruction) -> Result<(), super::JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_lane_stack_sites = fn(&mut Vm) -> Option<LaneSites>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_resolve_native_program =
    fn(&mut Vm, &str, &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_prepare_native_script =
    fn(&mut Vm, NativeJsProgram) -> Result<crate::PreparedScript, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_attach_native_js =
    fn(&mut Vm, ProgramId, &NativeJsCode) -> Result<(), String>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_innermost_lane_state = fn(&Vm) -> [Value; INNERMOST_STATE_LEN];
#[allow(non_camel_case_types)]
pub type quench_engine_vm_run_lane_job = fn(
    &mut Vm,
    &ResidualProgram,
    JobRoot,
    *const FrameRecord,
    JobResume,
) -> Result<JobEnd, JobResume>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_specialized_operations_enabled = fn(&Vm, &ResidualProgram) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_call_stored_setter =
    fn(&mut Vm, &ResidualProgram, u16, Value, Value, Value) -> Result<Value, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_enter_with_scope = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_store_native_module_program =
    fn(&mut Vm, NativeJsProgram) -> Result<ProgramId, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_kept_native_module_program =
    fn(&mut Vm, &crate::ModuleSource) -> Result<Option<ProgramId>, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_run_chained_lane_job = fn(
    &mut Vm,
    &ResidualProgram,
    (JobRoot, *const FrameRecord),
    JobResume,
    &mut Vec<PendingGeneralCall>,
) -> Result<JobEnd, JobResume>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_report_lane_plan = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_rebind_lane_field_entries = fn(&Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_finish_lane_callback = fn(&mut Vm, PreparedLaneCallback) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_call_prepared_lane =
    fn(&mut Vm, &mut PreparedLaneCallback, &[Value]) -> Option<Result<Value, JsError>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_prepare_lane_callback =
    fn(&mut Vm, Value, Value) -> Option<PreparedLaneCallback>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_native_callback_in_lane =
    fn(&mut Vm, Value, Value, &[Value]) -> Option<Result<Value, JsError>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_callee_runs_beside_activations = fn(&Vm, Value) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_deferred_callback_in_lane =
    fn(&mut Vm, Value, Value, &[Value]) -> Option<Result<Value, JsError>>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_execution_mode = fn(&Vm) -> ExecutionMode;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_load_ahead_images = fn(&mut Vm, AheadImages) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_set_execution_mode = fn(&mut Vm, ExecutionMode) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_enable_lane_methods = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_compile_wasm_eagerly = fn(&mut Vm) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_native_execution_rejections = fn(&Vm) -> u64;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_set_native_program_resolver_boxed =
    fn(&mut Vm, Box<NativeProgramResolver>) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_vm_execute_native_program =
    fn(&mut Vm, &NativeJsProgram, bool) -> Result<Value, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_execute_native_after_scripts =
    fn(&mut Vm, &[NativeJsProgram], &NativeJsProgram) -> Result<Value, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_vm_execute_native_module_graph =
    fn(&mut Vm, &[NativeJsProgram], &[NativeJsProgram], &NativeJsProgram) -> Result<Value, JsError>;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_flush_retired_writers = fn() -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_fn_direct_memory = fn(&Vm, Value) -> Option<(*mut u8, usize)>;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_in_place_in_loop = fn(Native) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_note_int_speculation_retired = fn() -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_retire_running_lane_context = fn() -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_fn_names_dead_callee =
    fn(&[InlinedCall], &[DirectCallee], &dyn Fn(Value) -> bool) -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_census = fn() -> (u64, u64, u64);
#[allow(non_camel_case_types)]
pub type quench_engine_fn_jit_wasm_selective_enabled = fn() -> bool;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_candidate_rejection_reason = fn(&ResidualProgram, u32) -> &'static str;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_settle_name_record = fn(&LaneView, usize, Op, bool) -> ();
#[allow(non_camel_case_types)]
pub type quench_engine_fn_native_js_lane_helpers = fn() -> *const ();
#[allow(non_camel_case_types)]
pub type quench_engine_fn_native_js_operation_entry_for =
    fn(usize) -> Option<NativeJsOperationEntry>;
#[allow(non_camel_case_types)]
pub type quench_engine_fn_declare_regions = fn(&mut ir::Function) -> ();

const _: signatures::quench_engine_vm_nested_lane_run = quench_engine_vm_nested_lane_run;
const _: signatures::quench_engine_vm_restore_native_snapshot =
    quench_engine_vm_restore_native_snapshot;
const _: signatures::quench_engine_fn_define_lane_helper_symbols =
    quench_engine_fn_define_lane_helper_symbols;
const _: signatures::quench_engine_fn_js_semantic_callout_single =
    quench_engine_fn_js_semantic_callout_single;
const _: signatures::quench_engine_vm_install_wasm_instance =
    quench_engine_vm_install_wasm_instance;
const _: signatures::quench_engine_vm_bind_wasm_instance = quench_engine_vm_bind_wasm_instance;
const _: signatures::quench_engine_vm_run_compiled = quench_engine_vm_run_compiled;
const _: signatures::quench_engine_vm_materialize_deferred_lane =
    quench_engine_vm_materialize_deferred_lane;
const _: signatures::quench_engine_vm_wasm_instance_address =
    quench_engine_vm_wasm_instance_address;
const _: signatures::quench_engine_vm_running_owner = quench_engine_vm_running_owner;
const _: signatures::quench_engine_vm_offer_compiled = quench_engine_vm_offer_compiled;
const _: signatures::quench_engine_vm_run_offered = quench_engine_vm_run_offered;
const _: signatures::quench_engine_vm_js_jit_compiled_call = quench_engine_vm_js_jit_compiled_call;
const _: signatures::quench_engine_vm_admits_in_lane = quench_engine_vm_admits_in_lane;
const _: signatures::quench_engine_vm_may_run_in_lane = quench_engine_vm_may_run_in_lane;
const _: signatures::quench_engine_vm_entry_lane_view = quench_engine_vm_entry_lane_view;
const _: signatures::quench_engine_vm_hot_loop_lane_view = quench_engine_vm_hot_loop_lane_view;
const _: signatures::quench_engine_vm_runs_call_in_lane = quench_engine_vm_runs_call_in_lane;
const _: signatures::quench_engine_vm_tier_may_run = quench_engine_vm_tier_may_run;
const _: signatures::quench_engine_vm_view_any_in_lane = quench_engine_vm_view_any_in_lane;
const _: signatures::quench_engine_vm_runs_in_lane = quench_engine_vm_runs_in_lane;
const _: signatures::quench_engine_vm_run_fast_lane = quench_engine_vm_run_fast_lane;
const _: signatures::quench_engine_vm_js_tier_frame_entry = quench_engine_vm_js_tier_frame_entry;
const _: signatures::quench_engine_vm_trap_result_error = quench_engine_vm_trap_result_error;
const _: signatures::quench_engine_vm_completed_call_value = quench_engine_vm_completed_call_value;
const _: signatures::quench_engine_vm_record_native_execution_rejection =
    quench_engine_vm_record_native_execution_rejection;
const _: signatures::quench_engine_vm_runs_windows_in_lane = quench_engine_vm_runs_windows_in_lane;
const _: signatures::quench_engine_vm_wasm_table_step = quench_engine_vm_wasm_table_step;
const _: signatures::quench_engine_vm_lane_stack_sites = quench_engine_vm_lane_stack_sites;
const _: signatures::quench_engine_vm_resolve_native_program =
    quench_engine_vm_resolve_native_program;
const _: signatures::quench_engine_vm_prepare_native_script =
    quench_engine_vm_prepare_native_script;
const _: signatures::quench_engine_vm_attach_native_js = quench_engine_vm_attach_native_js;
const _: signatures::quench_engine_vm_innermost_lane_state = quench_engine_vm_innermost_lane_state;
const _: signatures::quench_engine_vm_run_lane_job = quench_engine_vm_run_lane_job;
const _: signatures::quench_engine_vm_specialized_operations_enabled =
    quench_engine_vm_specialized_operations_enabled;
const _: signatures::quench_engine_vm_call_stored_setter = quench_engine_vm_call_stored_setter;
const _: signatures::quench_engine_vm_enter_with_scope = quench_engine_vm_enter_with_scope;
const _: signatures::quench_engine_vm_store_native_module_program =
    quench_engine_vm_store_native_module_program;
const _: signatures::quench_engine_vm_kept_native_module_program =
    quench_engine_vm_kept_native_module_program;
const _: signatures::quench_engine_vm_run_chained_lane_job = quench_engine_vm_run_chained_lane_job;
const _: signatures::quench_engine_vm_report_lane_plan = quench_engine_vm_report_lane_plan;
const _: signatures::quench_engine_vm_rebind_lane_field_entries =
    quench_engine_vm_rebind_lane_field_entries;
const _: signatures::quench_engine_vm_finish_lane_callback = quench_engine_vm_finish_lane_callback;
const _: signatures::quench_engine_vm_call_prepared_lane = quench_engine_vm_call_prepared_lane;
const _: signatures::quench_engine_vm_prepare_lane_callback =
    quench_engine_vm_prepare_lane_callback;
const _: signatures::quench_engine_vm_native_callback_in_lane =
    quench_engine_vm_native_callback_in_lane;
const _: signatures::quench_engine_vm_callee_runs_beside_activations =
    quench_engine_vm_callee_runs_beside_activations;
const _: signatures::quench_engine_vm_deferred_callback_in_lane =
    quench_engine_vm_deferred_callback_in_lane;
const _: signatures::quench_engine_vm_execution_mode = quench_engine_vm_execution_mode;
const _: signatures::quench_engine_vm_load_ahead_images = quench_engine_vm_load_ahead_images;
const _: signatures::quench_engine_vm_set_execution_mode = quench_engine_vm_set_execution_mode;
const _: signatures::quench_engine_vm_enable_lane_methods = quench_engine_vm_enable_lane_methods;
const _: signatures::quench_engine_vm_compile_wasm_eagerly = quench_engine_vm_compile_wasm_eagerly;
const _: signatures::quench_engine_vm_native_execution_rejections =
    quench_engine_vm_native_execution_rejections;
const _: signatures::quench_engine_vm_set_native_program_resolver_boxed =
    quench_engine_vm_set_native_program_resolver_boxed;
const _: signatures::quench_engine_vm_execute_native_program =
    quench_engine_vm_execute_native_program;
const _: signatures::quench_engine_vm_execute_native_after_scripts =
    quench_engine_vm_execute_native_after_scripts;
const _: signatures::quench_engine_vm_execute_native_module_graph =
    quench_engine_vm_execute_native_module_graph;
const _: signatures::quench_engine_fn_flush_retired_writers =
    quench_engine_fn_flush_retired_writers;
const _: signatures::quench_engine_fn_direct_memory = quench_engine_fn_direct_memory;
const _: signatures::quench_engine_fn_in_place_in_loop = quench_engine_fn_in_place_in_loop;
const _: signatures::quench_engine_fn_note_int_speculation_retired =
    quench_engine_fn_note_int_speculation_retired;
const _: signatures::quench_engine_fn_retire_running_lane_context =
    quench_engine_fn_retire_running_lane_context;
const _: signatures::quench_engine_fn_names_dead_callee = quench_engine_fn_names_dead_callee;
const _: signatures::quench_engine_fn_census = quench_engine_fn_census;
const _: signatures::quench_engine_fn_jit_wasm_selective_enabled =
    quench_engine_fn_jit_wasm_selective_enabled;
const _: signatures::quench_engine_fn_candidate_rejection_reason =
    quench_engine_fn_candidate_rejection_reason;
const _: signatures::quench_engine_fn_settle_name_record = quench_engine_fn_settle_name_record;
const _: signatures::quench_engine_fn_native_js_lane_helpers =
    quench_engine_fn_native_js_lane_helpers;
const _: signatures::quench_engine_fn_native_js_operation_entry_for =
    quench_engine_fn_native_js_operation_entry_for;
const _: signatures::quench_engine_fn_declare_regions = quench_engine_fn_declare_regions;
