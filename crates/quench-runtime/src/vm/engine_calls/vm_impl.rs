//! The `EngineVm` methods of `Vm`, each forwarding to an entry declared in `engine_calls`.
use super::*;

impl EngineVm for Vm {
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
        read_host: impl FnOnce(&mut dyn Host, &mut crate::SnapshotReader<'_, '_>) -> Result<(), String>,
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
    #[inline(always)]
    fn install_wasm_instance(&mut self, env: Value, program: ProgramId) -> Option<()> {
        quench_engine_vm_install_wasm_instance(self, env, program)
    }
    #[inline(always)]
    fn bind_wasm_instance(&mut self, env: Value, program: ProgramId) -> Option<()> {
        quench_engine_vm_bind_wasm_instance(self, env, program)
    }
    #[inline(always)]
    fn run_compiled(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        quench_engine_vm_run_compiled(self, program, env, id, args)
    }
    #[inline(always)]
    fn materialize_deferred_lane(&mut self) {
        quench_engine_vm_materialize_deferred_lane(self)
    }
    #[inline(always)]
    fn wasm_instance_address(&self, env: Value, program: ProgramId) -> Option<usize> {
        quench_engine_vm_wasm_instance_address(self, env, program)
    }
    #[inline(always)]
    fn running_owner(&mut self) -> VarOwner {
        quench_engine_vm_running_owner(self)
    }
    #[inline(always)]
    fn offer_compiled(&mut self, caller: usize, id: u32) -> Option<std::rc::Rc<CompiledProgram>> {
        quench_engine_vm_offer_compiled(self, caller, id)
    }
    #[inline(always)]
    fn run_offered(
        &mut self,
        compiled: std::rc::Rc<CompiledProgram>,
        caller: usize,
        id: u32,
        window: crate::bytecode::RegisterWindow,
    ) -> Option<Result<Value, JsError>> {
        quench_engine_vm_run_offered(self, compiled, caller, id, window)
    }
    #[inline(always)]
    fn js_jit_compiled_call(
        &mut self,
        program: &ResidualProgram,
        arg1: (ProgramId, u32),
        returns: bool,
        arguments: &[Value],
    ) -> Option<Value> {
        quench_engine_vm_js_jit_compiled_call(self, program, arg1, returns, arguments)
    }
    #[inline(always)]
    fn admits_in_lane(&self, program: ProgramId, code: &ResidualProgram) -> bool {
        quench_engine_vm_admits_in_lane(self, program, code)
    }
    #[inline(always)]
    fn may_run_in_lane(&self, program: ProgramId, code: &ResidualProgram) -> bool {
        quench_engine_vm_may_run_in_lane(self, program, code)
    }
    #[inline(always)]
    fn entry_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView {
        quench_engine_vm_entry_lane_view(self, program, function)
    }
    #[inline(always)]
    fn hot_loop_lane_view(&self, program: ProgramId, function: u32) -> *const LaneView {
        quench_engine_vm_hot_loop_lane_view(self, program, function)
    }
    #[inline(always)]
    unsafe fn runs_call_in_lane(view: *const LaneView) -> bool {
        // SAFETY: the caller upholds `runs_call_in_lane`'s contract, which is this one's.
        unsafe { quench_engine_vm_runs_call_in_lane(view) }
    }
    #[inline(always)]
    fn tier_may_run(&self, tiers: &[crate::jit_mode::Tier]) -> bool {
        quench_engine_vm_tier_may_run(self, tiers)
    }
    #[inline(always)]
    fn view_any_in_lane(&self, program: ProgramId, function: u32) -> Option<*const LaneView> {
        quench_engine_vm_view_any_in_lane(self, program, function)
    }
    #[inline(always)]
    unsafe fn runs_in_lane(view: *const LaneView, pc: usize) -> bool {
        // SAFETY: the caller upholds `runs_in_lane`'s contract, which is this one's.
        unsafe { quench_engine_vm_runs_in_lane(view, pc) }
    }
    #[inline(always)]
    unsafe fn run_fast_lane(
        &mut self,
        code: &ResidualProgram,
        program: ProgramId,
        view: *const LaneView,
        frame: &mut usize,
        pc: usize,
        pending: &mut Vec<PendingGeneralCall>,
        executing: &mut crate::vm::dispatch_frame::ExecutingProgram,
        inline_calls: bool,
    ) -> usize {
        // SAFETY: the caller upholds `run_fast_lane`'s contract, which is this one's.
        unsafe {
            quench_engine_vm_run_fast_lane(
                self,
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
    #[inline(always)]
    fn js_tier_frame_entry(&mut self, program: &ResidualProgram, frame: usize) -> Option<usize> {
        quench_engine_vm_js_tier_frame_entry(self, program, frame)
    }
    #[inline(always)]
    fn trap_result_error(
        &mut self,
        p: &ResidualProgram,
        pending: &PendingGeneralCall,
        frame: usize,
        value: Value,
    ) -> Option<(u32, JsError)> {
        quench_engine_vm_trap_result_error(self, p, pending, frame, value)
    }
    #[inline(always)]
    fn completed_call_value(
        &self,
        completion: &CallCompletion,
        caller: usize,
        destination: crate::bytecode::Register,
        value: Value,
    ) -> Value {
        quench_engine_vm_completed_call_value(self, completion, caller, destination, value)
    }
    #[inline(always)]
    fn record_native_execution_rejection(&mut self) {
        quench_engine_vm_record_native_execution_rejection(self)
    }
    #[inline(always)]
    fn runs_windows_in_lane(&self) -> bool {
        quench_engine_vm_runs_windows_in_lane(self)
    }
    #[inline(always)]
    fn wasm_table_step(&mut self, f: usize, i: WideInstruction) -> Result<(), super::JsError> {
        quench_engine_vm_wasm_table_step(self, f, i)
    }
    #[inline(always)]
    fn stack_sites_in_lane(&mut self) -> Option<LaneSites> {
        quench_engine_vm_lane_stack_sites(self)
    }
    #[inline(always)]
    fn resolve_native_program(
        &mut self,
        name: &str,
        parts: &[&str],
    ) -> Result<Option<NativeJsProgram>, crate::NativeSourceError> {
        quench_engine_vm_resolve_native_program(self, name, parts)
    }
    #[inline(always)]
    fn prepare_native_script(
        &mut self,
        native: NativeJsProgram,
    ) -> Result<crate::PreparedScript, JsError> {
        quench_engine_vm_prepare_native_script(self, native)
    }
    #[inline(always)]
    fn attach_native_js(&mut self, id: ProgramId, code: &NativeJsCode) -> Result<(), String> {
        quench_engine_vm_attach_native_js(self, id, code)
    }
    #[inline(always)]
    fn innermost_lane_state(&self) -> [Value; INNERMOST_STATE_LEN] {
        quench_engine_vm_innermost_lane_state(self)
    }
    #[inline(always)]
    fn run_lane_job(
        &mut self,
        code: &ResidualProgram,
        job: JobRoot,
        frame: *const FrameRecord,
        resume: JobResume,
    ) -> Result<JobEnd, JobResume> {
        quench_engine_vm_run_lane_job(self, code, job, frame, resume)
    }
    #[inline(always)]
    fn specialized_operations_enabled(&self, program: &ResidualProgram) -> bool {
        quench_engine_vm_specialized_operations_enabled(self, program)
    }
    #[inline(always)]
    fn call_stored_setter(
        &mut self,
        p: &ResidualProgram,
        site: u16,
        setter: Value,
        object: Value,
        value: Value,
    ) -> Result<Value, JsError> {
        quench_engine_vm_call_stored_setter(self, p, site, setter, object, value)
    }
    #[inline(always)]
    fn enter_with_scope(&mut self) {
        quench_engine_vm_enter_with_scope(self)
    }
    #[inline(always)]
    fn store_native_module_program(
        &mut self,
        native: NativeJsProgram,
    ) -> Result<ProgramId, JsError> {
        quench_engine_vm_store_native_module_program(self, native)
    }
    #[inline(always)]
    fn kept_native_module_program(
        &mut self,
        module: &crate::ModuleSource,
    ) -> Result<Option<ProgramId>, JsError> {
        quench_engine_vm_kept_native_module_program(self, module)
    }
    #[inline(always)]
    fn run_chained_lane_job(
        &mut self,
        code: &ResidualProgram,
        arg1: (JobRoot, *const FrameRecord),
        resume: JobResume,
        pending: &mut Vec<PendingGeneralCall>,
    ) -> Result<JobEnd, JobResume> {
        quench_engine_vm_run_chained_lane_job(self, code, arg1, resume, pending)
    }
    #[inline(always)]
    fn report_lane_plan(&mut self) {
        quench_engine_vm_report_lane_plan(self)
    }
    #[inline(always)]
    fn rebind_lane_field_entries(&self) {
        quench_engine_vm_rebind_lane_field_entries(self)
    }
    #[inline(always)]
    fn finish_lane_callback(&mut self, prepared: PreparedLaneCallback) {
        quench_engine_vm_finish_lane_callback(self, prepared)
    }
    #[inline(always)]
    fn call_prepared_lane(
        &mut self,
        prepared: &mut PreparedLaneCallback,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        quench_engine_vm_call_prepared_lane(self, prepared, args)
    }
    #[inline(always)]
    fn prepare_lane_callback(
        &mut self,
        callee: Value,
        receiver: Value,
    ) -> Option<PreparedLaneCallback> {
        quench_engine_vm_prepare_lane_callback(self, callee, receiver)
    }
    #[inline(always)]
    fn native_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        quench_engine_vm_native_callback_in_lane(self, callee, receiver, args)
    }
    #[inline(always)]
    fn callee_runs_beside_activations(&self, callee: Value) -> bool {
        quench_engine_vm_callee_runs_beside_activations(self, callee)
    }
    #[inline(always)]
    fn deferred_callback_in_lane(
        &mut self,
        callee: Value,
        receiver: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        quench_engine_vm_deferred_callback_in_lane(self, callee, receiver, args)
    }
    #[inline(always)]
    fn execution_mode(&self) -> ExecutionMode {
        quench_engine_vm_execution_mode(self)
    }
    #[inline(always)]
    fn load_ahead_images(&mut self, images: AheadImages) -> Result<(), String> {
        quench_engine_vm_load_ahead_images(self, images)
    }
    #[inline(always)]
    fn set_execution_mode(&mut self, mode: ExecutionMode) {
        quench_engine_vm_set_execution_mode(self, mode)
    }
    #[inline(always)]
    fn enable_lane_methods(&mut self) {
        quench_engine_vm_enable_lane_methods(self)
    }
    #[inline(always)]
    fn compile_wasm_eagerly(&mut self) {
        quench_engine_vm_compile_wasm_eagerly(self)
    }
    #[inline(always)]
    fn native_execution_rejections(&self) -> u64 {
        quench_engine_vm_native_execution_rejections(self)
    }
    #[inline(always)]
    fn set_native_program_resolver_boxed(&mut self, resolver: Box<NativeProgramResolver>) {
        quench_engine_vm_set_native_program_resolver_boxed(self, resolver)
    }
    #[inline(always)]
    fn execute_native_program(
        &mut self,
        native: &NativeJsProgram,
        drain_jobs: bool,
    ) -> Result<Value, JsError> {
        quench_engine_vm_execute_native_program(self, native, drain_jobs)
    }
    #[inline(always)]
    fn execute_native_after_scripts(
        &mut self,
        scripts: &[NativeJsProgram],
        native: &NativeJsProgram,
    ) -> Result<Value, JsError> {
        quench_engine_vm_execute_native_after_scripts(self, scripts, native)
    }
    #[inline(always)]
    fn execute_native_module_graph(
        &mut self,
        scripts: &[NativeJsProgram],
        modules: &[NativeJsProgram],
        native: &NativeJsProgram,
    ) -> Result<Value, JsError> {
        quench_engine_vm_execute_native_module_graph(self, scripts, modules, native)
    }
}
