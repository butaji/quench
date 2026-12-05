//! The `EngineVm` trait: the core's view of the engine's entries on `Vm`.
use super::*;

/// The engine's methods of `Vm` that the core calls.
pub trait EngineVm {
    /// `run` over a lane stack of its own (`nested_lane_run` in the engine).
    fn nested_lane_run<T>(&mut self, innermost: [Value; 2], run: impl FnOnce(&mut Vm) -> T) -> T;
    fn restore_native_snapshot(
        &mut self,
        bytes: crate::KeptBytes,
        native: &NativeJsProgram,
        read_host: impl FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String>,
    ) -> Result<(), JsError>;
    fn set_native_program_resolver(
        &mut self,
        resolver: impl Fn(&str, &[&str]) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>
        + 'static,
    );
    fn install_wasm_instance(&mut self, env: Value, program: ProgramId) -> Option<()>;
    fn bind_wasm_instance(&mut self, env: Value, program: ProgramId) -> Option<()>;
    fn run_compiled(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
        args: &[Value],
    ) -> Option<Result<Value, JsError>>;
    fn materialize_deferred_lane(&mut self) -> ();
    fn wasm_instance_address(&self, env: Value, program: ProgramId) -> Option<usize>;
    fn running_owner(&mut self) -> VarOwner;
    fn offer_compiled(&mut self, caller: usize, id: u32) -> Option<std::rc::Rc<CompiledProgram>>;
    fn run_offered(
        &mut self,
        compiled: std::rc::Rc<CompiledProgram>,
        caller: usize,
        id: u32,
        window: crate::bytecode::RegisterWindow,
    ) -> Option<Result<Value, JsError>>;
    fn js_jit_compiled_call(
        &mut self,
        program: &ResidualProgram,
        arg1: (ProgramId, u32),
        returns: bool,
        arguments: &[Value],
    ) -> Option<Value>;
    fn admits_in_lane(&self, program: ProgramId, code: &ResidualProgram) -> bool;
    fn may_run_in_lane(&self, program: ProgramId, code: &ResidualProgram) -> bool;
    fn entry_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView;
    fn hot_loop_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView;
    fn runs_call_in_lane(view: *const LaneView) -> bool;
    fn tier_may_run(&self, tiers: &[crate::jit_mode::Tier]) -> bool;
    fn view_any_in_lane(&self, program: ProgramId, function: u32) -> Option<*const LaneView>;
    fn runs_in_lane(view: *const LaneView, pc: usize) -> bool;
    fn run_fast_lane(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        view: *const LaneView,
        frame: &mut usize,
        pc: usize,
        pending: &mut Vec<PendingGeneralCall>,
        executing: &mut crate::vm::dispatch_frame::ExecutingProgram,
        inline_calls: bool,
    ) -> usize;
    fn js_tier_frame_entry(&mut self, program: &ResidualProgram, frame: usize) -> Option<usize>;
    fn trap_result_error(
        &mut self,
        p: &ResidualProgram,
        pending: &PendingGeneralCall,
        frame: usize,
        value: Value,
    ) -> Option<(u32, JsError)>;
    fn completed_call_value(
        &self,
        completion: &CallCompletion,
        caller: usize,
        destination: crate::bytecode::Register,
        value: Value,
    ) -> Value;
    fn record_native_execution_rejection(&mut self) -> ();
    fn runs_windows_in_lane(&self) -> bool;
    fn wasm_table_step(&mut self, f: usize, i: WideInstruction) -> Result<(), super::JsError>;
    // HAND-WRITTEN [lane handler]
    // Why: forwards the lane stack site query to the engine lane function by hand, adding a dispatch layer
    // Delete by: delete the forwarding and let callers ask the staged row for its sites through its effects query
    fn lane_stack_sites(&mut self) -> Option<LaneSites>;
    fn resolve_native_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Result<Option<NativeJsProgram>, crate::NativeSourceError>;
    fn prepare_native_script(
        &mut self,
        native: NativeJsProgram,
    ) -> Result<crate::PreparedScript, JsError>;
    fn attach_native_js(&mut self, id: ProgramId, code: &NativeJsCode) -> Result<(), String>;
    fn innermost_lane_state(&self) -> [Value; INNERMOST_STATE_LEN];
    fn run_lane_job(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        frame: *const FrameRecord,
        resume: JobResume,
    ) -> Result<JobEnd, JobResume>;
    fn specialized_operations_enabled(&self, program: &ResidualProgram) -> bool;
    fn call_stored_setter(
        &mut self,
        p: &ResidualProgram,
        site: u16,
        setter: Value,
        object: Value,
        value: Value,
    ) -> Result<Value, JsError>;
    fn enter_with_scope(&mut self) -> ();
    fn store_native_module_program(
        &mut self,
        native: NativeJsProgram,
    ) -> Result<ProgramId, JsError>;
    fn kept_native_module_program(
        &mut self,
        module: &crate::ModuleSource,
    ) -> Result<Option<ProgramId>, JsError>;
    fn run_chained_lane_job(
        &mut self,
        code: &ResidualProgram,
        arg1: (JobRoot, *const FrameRecord),
        resume: JobResume,
        pending: &mut Vec<PendingGeneralCall>,
    ) -> Result<JobEnd, JobResume>;
    fn report_lane_plan(&mut self) -> ();
    fn rebind_lane_field_entries(&self) -> ();
    fn finish_lane_callback(&mut self, prepared: PreparedLaneCallback) -> ();
    fn call_prepared_lane(
        &mut self,
        prepared: &mut PreparedLaneCallback,
        args: &[Value],
    ) -> Option<Result<Value, JsError>>;
    fn prepare_lane_callback(
        &mut self,
        callee: Value,
        receiver: Value,
    ) -> Option<PreparedLaneCallback>;
    fn native_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>>;
    fn callee_runs_beside_activations(&self, callee: Value) -> bool;
    fn deferred_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>>;
    fn execution_mode(&self) -> ExecutionMode;
    fn load_ahead_images(&mut self, images: AheadImages) -> ();
    fn set_execution_mode(&mut self, mode: ExecutionMode) -> ();
    fn enable_lane_methods(&mut self) -> ();
    fn compile_wasm_eagerly(&mut self) -> ();
    fn native_execution_rejections(&self) -> u64;
    fn set_native_program_resolver_boxed(&mut self, resolver: Box<NativeProgramResolver>) -> ();
    fn execute_native_program(
        &mut self,
        native: &NativeJsProgram,
        drain_jobs: bool,
    ) -> Result<Value, JsError>;
    fn execute_native_after_scripts(
        &mut self,
        scripts: &[NativeJsProgram],
        native: &NativeJsProgram,
    ) -> Result<Value, JsError>;
    fn execute_native_module_graph(
        &mut self,
        scripts: &[NativeJsProgram],
        modules: &[NativeJsProgram],
        native: &NativeJsProgram,
    ) -> Result<Value, JsError>;
}
