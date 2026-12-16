//! Calls from the VM core into its engine layer (`quench-runtime-engine`: the lane handlers and
//! compiled tiers). Each is a link-time symbol the engine defines (`#[unsafe(no_mangle)]`), checked
//! against `signatures` there, so a signature change fails the engine's build. The core sees `Vm`
//! methods through `EngineVm`, which the engine itself does not import, so its own calls stay
//! direct.
#![allow(clippy::too_many_arguments)]
use super::activation::{FrameRecord, JobResume, JobRoot};
use super::dispatch_frame::PendingGeneralCall;
use super::engine_types::CallContext;
use super::engine_types::*;
use super::*;

mod contract;
use contract::define_engine_contract;

define_engine_contract! {
    extern_only {
        safe fn quench_engine_vm_nested_lane_run(
            this: &mut Vm,
            innermost: [Value; 2],
            run: &mut dyn FnMut(&mut Vm),
        );
        safe fn quench_engine_vm_restore_native_snapshot(
            this: &mut Vm,
            bytes: crate::KeptBytes,
            native: &NativeJsProgram,
            read_host: Box<
                dyn FnOnce(&mut dyn Host, &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<()>
                    + '_,
            >,
        ) -> Result<(), JsError> => for<'a> fn(
            &mut Vm,
            crate::KeptBytes,
            &NativeJsProgram,
            Box<dyn FnOnce(&mut dyn Host, &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<()> + 'a>,
        ) -> Result<(), JsError>;
        #[cfg(feature = "native-execution")]
        unsafe fn quench_engine_fn_js_semantic_callout_single(
            operation: Option<StaticJsOperation>,
            context: *mut CallContext,
            function: u64,
            arguments: *const u64,
            result: *mut u64,
        ) -> i64;
    }
    traits {
        /// The engine's methods of `Vm` that the core calls.
        trait EngineVm for Vm {
            extra_trait {
                /// `run` over a lane stack of its own (`nested_lane_run` in the engine).
                fn nested_lane_run<T>(&mut self, innermost: [Value; 2], run: impl FnOnce(&mut Vm) -> T) -> T;
                fn restore_native_snapshot(
                    &mut self,
                    bytes: crate::KeptBytes,
                    native: &NativeJsProgram,
                    read_host: impl FnOnce(&mut dyn Host, &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<()>,
                ) -> Result<(), JsError>;
                fn set_native_program_resolver(
                    &mut self,
                    resolver: impl Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>
                    + 'static,
                );
            }
            extra_impl {
                fn nested_lane_run<T>(&mut self, innermost: [Value; 2], run: impl FnOnce(&mut Vm) -> T) -> T {
                    let (mut run, mut out) = (Some(run), None);
                    quench_engine_vm_nested_lane_run(self, innermost, &mut |vm| {
                        out = Some((run.take().expect("a nested run runs once"))(vm))
                    });
                    out.expect("the nested run ran")
                }
                fn restore_native_snapshot(
                    &mut self,
                    bytes: crate::KeptBytes,
                    native: &NativeJsProgram,
                    read_host: impl FnOnce(&mut dyn Host, &mut crate::snapshot::Reader<'_>) -> crate::snapshot::SnapshotResult<()>,
                ) -> Result<(), JsError> {
                    quench_engine_vm_restore_native_snapshot(self, bytes, native, Box::new(read_host))
                }
                fn set_native_program_resolver(
                    &mut self,
                    resolver: impl Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>
                    + 'static,
                ) {
                    self.set_native_program_resolver_boxed(Box::new(resolver));
                }
            }
            mut_methods {
                safe fn install_wasm_instance => quench_engine_vm_install_wasm_instance(env: Value, program: ProgramId) -> Option<()>;
                safe fn bind_wasm_instance => quench_engine_vm_bind_wasm_instance(env: Value, program: ProgramId) -> Option<()>;
                safe fn run_compiled => quench_engine_vm_run_compiled(program: ProgramId, env: Value, id: u32, args: &[Value]) -> Option<Result<Value, JsError>>;
                safe fn materialize_deferred_lane => quench_engine_vm_materialize_deferred_lane() -> ();
                safe fn running_owner => quench_engine_vm_running_owner() -> VarOwner;
                safe fn offer_compiled => quench_engine_vm_offer_compiled(caller: usize, id: u32) -> Option<std::rc::Rc<CompiledProgram>>;
                safe fn run_offered => quench_engine_vm_run_offered(compiled: std::rc::Rc<CompiledProgram>, caller: usize, id: u32, window: crate::bytecode::RegisterWindow) -> Option<Result<Value, JsError>>;
                unsafe fn run_fast_lane => quench_engine_vm_run_fast_lane(code: &ResidualProgram, program: ProgramId, view: *const LaneView, frame: &mut usize, pc: usize, pending: &mut Vec<PendingGeneralCall>, executing: &mut crate::vm::dispatch_frame::ExecutingProgram, inline_calls: bool) -> usize;
                safe fn trap_result_error => quench_engine_vm_trap_result_error(p: &ResidualProgram, pending: &crate::vm::dispatch_frame::CallRecord, frame: usize, value: Value) -> Option<(u32, JsError)>;
                safe fn record_native_execution_rejection => quench_engine_vm_record_native_execution_rejection() -> ();
                safe fn wasm_table_step => quench_engine_vm_wasm_table_step(f: usize, i: WideInstruction) -> Result<(), super::JsError>;
                safe fn stack_sites_in_lane => quench_engine_vm_lane_stack_sites() -> Option<LaneSites>;
                safe fn resolve_native_program => quench_engine_vm_resolve_native_program(name: &str, parts: &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>;
                safe fn prepare_native_script => quench_engine_vm_prepare_native_script(native: NativeJsProgram) -> Result<crate::PreparedScript, JsError>;
                safe fn attach_native_js => quench_engine_vm_attach_native_js(id: ProgramId, code: &NativeJsCode) -> Result<(), String>;
                safe fn run_lane_job => quench_engine_vm_run_lane_job(code: &ResidualProgram, job: JobRoot, frame: *const FrameRecord, resume: JobResume) -> Result<JobEnd, JobResume>;
                safe fn call_stored_setter => quench_engine_vm_call_stored_setter(p: &ResidualProgram, site: u16, setter: Value, object: Value, value: Value) -> Result<Value, JsError>;
                safe fn enter_with_scope => quench_engine_vm_enter_with_scope() -> ();
                safe fn store_native_module_program => quench_engine_vm_store_native_module_program(native: NativeJsProgram) -> Result<ProgramId, JsError>;
                safe fn kept_native_module_program => quench_engine_vm_kept_native_module_program(module: &crate::ModuleSource) -> Result<Option<ProgramId>, JsError>;
                safe fn run_chained_lane_job => quench_engine_vm_run_chained_lane_job(code: &ResidualProgram, arg1: (JobRoot, *const FrameRecord), resume: JobResume, pending: &mut Vec<PendingGeneralCall>) -> Result<JobEnd, JobResume>;
                safe fn report_lane_plan => quench_engine_vm_report_lane_plan() -> ();
                safe fn finish_lane_callback => quench_engine_vm_finish_lane_callback(prepared: PreparedLaneCallback) -> ();
                safe fn call_prepared_lane => quench_engine_vm_call_prepared_lane(prepared: &mut PreparedLaneCallback, args: &[Value]) -> Option<Result<Value, JsError>>;
                safe fn prepare_lane_callback => quench_engine_vm_prepare_lane_callback(callee: Value, receiver: Value) -> Option<PreparedLaneCallback>;
                safe fn native_callback_in_lane => quench_engine_vm_native_callback_in_lane(callee: Value, receiver: Value, args: &[Value]) -> Option<Result<Value, JsError>>;
                safe fn deferred_callback_in_lane => quench_engine_vm_deferred_callback_in_lane(callee: Value, receiver: Value, args: &[Value]) -> Option<Result<Value, JsError>>;
                safe fn load_ahead_images => quench_engine_vm_load_ahead_images(images: AheadImages) -> Result<(), String>;
                safe fn set_execution_mode => quench_engine_vm_set_execution_mode(mode: ExecutionMode) -> ();
                safe fn enable_lane_methods => quench_engine_vm_enable_lane_methods() -> ();
                safe fn compile_wasm_eagerly => quench_engine_vm_compile_wasm_eagerly() -> ();
                safe fn set_native_program_resolver_boxed => quench_engine_vm_set_native_program_resolver_boxed(resolver: Box<NativeProgramResolver>) -> ();
                safe fn execute_native_program => quench_engine_vm_execute_native_program(native: &NativeJsProgram, drain_jobs: bool) -> Result<Value, JsError>;
                safe fn execute_native_after_scripts => quench_engine_vm_execute_native_after_scripts(scripts: &[NativeJsProgram], native: &NativeJsProgram) -> Result<Value, JsError>;
                safe fn execute_native_module_graph => quench_engine_vm_execute_native_module_graph(scripts: &[NativeJsProgram], modules: &[NativeJsProgram], native: &NativeJsProgram) -> Result<Value, JsError>;
            }
            ref_methods {
                safe fn wasm_instance_address => quench_engine_vm_wasm_instance_address(env: Value, program: ProgramId) -> Option<usize>;
                safe fn admits_in_lane => quench_engine_vm_admits_in_lane(program: ProgramId, code: &ResidualProgram) -> bool;
                safe fn may_run_in_lane => quench_engine_vm_may_run_in_lane(program: ProgramId, code: &ResidualProgram) -> bool;
                safe fn entry_lane_view => quench_engine_vm_entry_lane_view(program: ProgramId, function: u32) -> *const LaneView;
                safe fn hot_loop_lane_view => quench_engine_vm_hot_loop_lane_view(program: ProgramId, function: u32) -> *const LaneView;
                safe fn tier_may_run => quench_engine_vm_tier_may_run(tiers: &[crate::jit_mode::Tier]) -> bool;
                safe fn view_any_in_lane => quench_engine_vm_view_any_in_lane(program: ProgramId, function: u32) -> Option<*const LaneView>;
                safe fn completed_call_value => quench_engine_vm_completed_call_value(completion: &CallCompletion, caller: usize, destination: crate::bytecode::Register, value: Value) -> Value;
                safe fn runs_windows_in_lane => quench_engine_vm_runs_windows_in_lane() -> bool;
                safe fn innermost_lane_state => quench_engine_vm_innermost_lane_state() -> [Value; INNERMOST_STATE_LEN];
                safe fn specialized_operations_enabled => quench_engine_vm_specialized_operations_enabled(program: &ResidualProgram) -> bool;
                safe fn callee_runs_beside_activations => quench_engine_vm_callee_runs_beside_activations(callee: Value) -> bool;
                safe fn execution_mode => quench_engine_vm_execution_mode() -> ExecutionMode;
                safe fn native_execution_rejections => quench_engine_vm_native_execution_rejections() -> u64;
            }
            assoc_methods {
                unsafe fn runs_call_in_lane => quench_engine_vm_runs_call_in_lane(view: *const LaneView) -> bool;
                unsafe fn runs_in_lane => quench_engine_vm_runs_in_lane(view: *const LaneView, pc: usize) -> bool;
            }
        }
    }
    free {
        /// Defines the lane helpers' named entries (`quench_lane_helper_<Name>`) an ahead image's object
        /// links against (`export_native_js_operations!`).
        safe fn define_lane_helper_symbols => quench_engine_fn_define_lane_helper_symbols();
        safe fn flush_retired_writers => quench_engine_fn_flush_retired_writers() -> ();
        safe fn direct_memory => quench_engine_fn_direct_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)>;
        safe fn in_place_in_loop => quench_engine_fn_in_place_in_loop(native: Native) -> bool;
        safe fn note_int_speculation_retired => quench_engine_fn_note_int_speculation_retired() -> bool;
        safe fn retire_running_lane_context => quench_engine_fn_retire_running_lane_context() -> ();
        /// Requickens every read memo's site and every linked call record to its row and empties both lists: the
        /// event that makes every memo and link stale (`LaneStack::clear_script_targets`).
        safe fn retire_resolved_calls => quench_engine_fn_retire_resolved_calls(calls: &mut ResolvedCalls) -> ();
        safe fn names_dead_callee => quench_engine_fn_names_dead_callee(inlined: &[InlinedCall], direct: &[DirectCallee], live: &dyn Fn(Value) -> bool) -> bool;
        safe fn settle_name_record => quench_engine_fn_settle_name_record(view: &LaneView, pc: usize, op: Op, lands: bool) -> ();
        safe fn native_js_lane_helpers => quench_engine_fn_native_js_lane_helpers() -> *const ();
        safe fn native_js_operation_entry_for => quench_engine_fn_native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry>;
        /// Drops the code generator's held compile context on its thread (`native_code::worker`), which the
        /// engine's build of the code generator releases.
        safe fn release_compile_context => quench_engine_fn_release_compile_context() -> ();
        safe fn fault_handler_prepare => quench_engine_fault_handler_prepare(signal: i32) -> ();
        unsafe fn fault_handler_resume => quench_engine_fault_handler_resume(
            signal: i32,
            info: *mut libc::siginfo_t,
            context: *mut libc::c_void,
        ) -> bool;
    }
}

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
    // The opcode resolves its operation statically; the boundary around the step is one body
    // for every opcode, in the engine (`js_semantic_callout_with`).
    let operation = const { static_operation::<OPCODE>() };
    // SAFETY: forwarded from this entry's native ABI contract. Invalid opcode
    // constants are reported inside the shared exception boundary.
    unsafe {
        quench_engine_fn_js_semantic_callout_single(
            operation,
            context.cast(),
            pc,
            arguments,
            result,
        )
    }
}

/// The operation an opcode resolves to statically; `None` for an invalid opcode.
#[cfg(feature = "native-execution")]
const fn static_operation<const OPCODE: usize>() -> Option<StaticJsOperation> {
    match Op::from_index(OPCODE) {
        Some(opcode) => Some(StaticJsOperation {
            opcode,
            execute: Vm::resolve_step_operation(opcode),
        }),
        None => None,
    }
}
