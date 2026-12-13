//! The lane's entries the compiled tiers call whose lane form is generic or speaks lane-only types: each is
//! stated here over plain types and trait objects, under a `quench_lane_*` symbol the compiled tiers declare
//! (`compiled::lane_interface`), and checked against that declaration.
use super::*;

/// Runs the loop kernel the record `ip` heads, if it holds one (`loop_kernel::kernel_at`, `enter_kernel`): whether it
/// ran any iteration.
///
/// # Safety
/// `cx` is the running lane's context, `ip` a live record of the view whose first record is `(*cx).base`.
#[unsafe(export_name = "quench_lane_kernel_ran")]
pub(crate) unsafe fn kernel_ran(cx: *mut LaneContext, ip: Ip) -> bool {
    // SAFETY: the caller's contract.
    unsafe { loop_kernel::kernel_at((*cx).base, ip) }
        .is_some_and(|kernel| unsafe { loop_kernel::enter_kernel(kernel, cx, (*cx).registers, ip) })
}
const _: [unsafe fn(*mut LaneContext, Ip) -> bool; 2] = [kernel_ran, crate::compiled::lane_interface::kernel_ran];

/// Whether a kernel runs the loop `span` in fewer instructions than a tier's rows (`LoopKernel::beats_rows`).
#[unsafe(export_name = "quench_lane_kernel_beats_rows")]
pub(crate) fn kernel_beats_rows(
    decoded: &[WideInstruction],
    constants: &[Value],
    function: &Function,
    span: (usize, usize),
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
) -> bool {
    loop_kernel::LoopKernel::beats_rows(decoded, constants, function, span, live)
}
const _: [fn(
    &[WideInstruction],
    &[Value],
    &Function,
    (usize, usize),
    Option<&quench_runtime::compile::liveness::RegisterMasks>,
) -> bool; 2] = [kernel_beats_rows, crate::compiled::lane_interface::kernel_beats_rows];

/// `call_body_forms::leaf_body` with the private-name test as a trait object.
#[unsafe(export_name = "quench_lane_leaf_body_of")]
pub(crate) fn leaf_body_of(
    body: &Function,
    code: &ResidualProgram,
    private: &dyn Fn(quench_runtime::bytecode::Atom) -> bool,
) -> Option<LeafForm> {
    call_body_forms::leaf_body(body, code, private)
}
const _: [fn(&Function, &ResidualProgram, &dyn Fn(quench_runtime::bytecode::Atom) -> bool) -> Option<LeafForm>; 2] =
    [leaf_body_of, crate::compiled::lane_interface::leaf_body_of];

/// `native_frames::in_innermost_frame` with the helper as a trait object.
#[unsafe(export_name = "quench_lane_in_innermost_frame_of")]
pub(crate) fn in_innermost_frame_of(cx: *mut LaneContext, helper: &mut dyn FnMut() -> u64) -> u64 {
    native_frames::in_innermost_frame(cx, helper)
}
const _: [fn(*mut LaneContext, &mut dyn FnMut() -> u64) -> u64; 2] =
    [in_innermost_frame_of, crate::compiled::lane_interface::in_innermost_frame_of];

/// `in_place_in_lane` with a Value-making operation as a trait object.
#[unsafe(export_name = "quench_lane_in_place_value_in_lane")]
pub(crate) fn in_place_value_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    operation: &mut dyn FnMut(&mut Vm, &ResidualProgram) -> Result<Value, JsError>,
) -> Option<Value> {
    in_place_in_lane(cx, ip, operation)
}
const _: [fn(*mut LaneContext, Ip, &mut dyn FnMut(&mut Vm, &ResidualProgram) -> Result<Value, JsError>) -> Option<Value>; 2] =
    [in_place_value_in_lane, crate::compiled::lane_interface::in_place_value_in_lane];

/// `Vm::script_call_entry`: the cached target of `callee`, in place.
#[unsafe(export_name = "quench_lane_script_call_entry")]
pub(crate) fn script_call_entry(vm: &Vm, callee: Value) -> Option<*const ScriptCallTarget> {
    vm.script_call_entry(callee)
}
const _: [fn(&Vm, Value) -> Option<*const ScriptCallTarget>; 2] =
    [script_call_entry, crate::compiled::lane_interface::script_call_entry];

/// `Vm::resolve_script_call_target`: resolve and cache `callee` as a lane call target.
#[unsafe(export_name = "quench_lane_resolve_script_call_target")]
pub(crate) fn resolve_script_call_target(vm: &mut Vm, code: &ResidualProgram, callee: Value) -> Option<ScriptCallTarget> {
    vm.resolve_script_call_target(code, callee)
}
const _: [fn(&mut Vm, &ResidualProgram, Value) -> Option<ScriptCallTarget>; 2] =
    [resolve_script_call_target, crate::compiled::lane_interface::resolve_script_call_target];

/// `Vm::stack_words_in_lane`: the words a lane run's direct calls push onto.
#[unsafe(export_name = "quench_lane_stack_words_in_lane")]
pub(crate) fn stack_words_in_lane(vm: &mut Vm, frames: usize) -> crate::compiled::lane_types::LaneStackWords {
    vm.stack_words_in_lane(frames)
}
const _: [fn(&mut Vm, usize) -> crate::compiled::lane_types::LaneStackWords; 2] =
    [stack_words_in_lane, crate::compiled::lane_interface::stack_words_in_lane];

/// `Vm::stack_entry_in_lane`: the per-entry words a lane run's direct calls push onto.
#[unsafe(export_name = "quench_lane_stack_entry_in_lane")]
pub(crate) fn stack_entry_in_lane(vm: &mut Vm, frames: usize) -> crate::compiled::lane_types::LaneStackEntry {
    vm.stack_entry_in_lane(frames)
}
const _: [fn(&mut Vm, usize) -> crate::compiled::lane_types::LaneStackEntry; 2] =
    [stack_entry_in_lane, crate::compiled::lane_interface::stack_entry_in_lane];

/// `Vm::stack_storage_in_lane`: the addresses of the lane stack's storage a lane run's direct calls push through.
#[unsafe(export_name = "quench_lane_stack_storage_in_lane")]
pub(crate) fn stack_storage_in_lane(vm: &Vm) -> crate::compiled::lane_types::LaneStackStorage {
    vm.stack_storage_in_lane()
}
const _: [fn(&Vm) -> crate::compiled::lane_types::LaneStackStorage; 2] =
    [stack_storage_in_lane, crate::compiled::lane_interface::stack_storage_in_lane];

/// `Vm::images_run_in_lane`: whether an AOT image's bodies run where the lane enters them.
#[unsafe(export_name = "quench_lane_images_run_in_lane")]
pub(crate) fn images_run_in_lane(vm: &Vm) -> bool {
    vm.images_run_in_lane()
}
const _: [fn(&Vm) -> bool; 2] = [images_run_in_lane, crate::compiled::lane_interface::images_run_in_lane];

/// `Vm::deferred_activations_run`: whether the deferred lane native call's activations run a function of `program`.
#[unsafe(export_name = "quench_lane_deferred_activations_run")]
pub(crate) fn deferred_activations_run(vm: &Vm, program: ProgramId) -> bool {
    vm.deferred_activations_run(program)
}
const _: [fn(&Vm, ProgramId) -> bool; 2] =
    [deferred_activations_run, crate::compiled::lane_interface::deferred_activations_run];

/// `LaneRecoverySpace::inlined`: the recovery space of a set of inlined frames.
#[unsafe(export_name = "quench_lane_recovery_space_inlined")]
pub(crate) fn recovery_space_inlined(frames: &[crate::compiled::InlinedCall]) -> LaneRecoverySpace {
    LaneRecoverySpace::inlined(frames)
}
const _: [fn(&[crate::compiled::InlinedCall]) -> LaneRecoverySpace; 2] =
    [recovery_space_inlined, crate::compiled::lane_interface::recovery_space_inlined];

/// `LaneRecoverySpace::reaching`: room for `registers` past a recovery space.
#[unsafe(export_name = "quench_lane_recovery_space_reaching")]
pub(crate) fn recovery_space_reaching(space: LaneRecoverySpace, registers: usize) -> LaneRecoverySpace {
    space.reaching(registers)
}
const _: [fn(LaneRecoverySpace, usize) -> LaneRecoverySpace; 2] =
    [recovery_space_reaching, crate::compiled::lane_interface::recovery_space_reaching];

/// `LaneStack::pop_observed_header`: pops the observed header the lane's last callout pushed.
#[unsafe(export_name = "quench_lane_lane_stack_pop_observed_header")]
pub(crate) fn lane_stack_pop_observed_header(stack: &mut LaneStack) {
    stack.pop_observed_header();
}
const _: [fn(&mut LaneStack); 2] =
    [lane_stack_pop_observed_header, crate::compiled::lane_interface::lane_stack_pop_observed_header];

/// `LaneStack::native_depth`: the native frames on the lane stack.
#[unsafe(export_name = "quench_lane_lane_stack_native_depth")]
pub(crate) fn lane_stack_native_depth(stack: &LaneStack) -> usize {
    stack.native_depth()
}
const _: [fn(&LaneStack) -> usize; 2] =
    [lane_stack_native_depth, crate::compiled::lane_interface::lane_stack_native_depth];

/// `LaneView::entry_cell`: the address of the view's entry cell.
#[unsafe(export_name = "quench_lane_lane_view_entry_cell")]
pub(crate) fn lane_view_entry_cell(view: &LaneView) -> usize {
    view.entry_cell()
}
const _: [fn(&LaneView) -> usize; 2] = [lane_view_entry_cell, crate::compiled::lane_interface::lane_view_entry_cell];

/// `LaneView::pinned_callee`: the published method and body a direct caller holds.
#[unsafe(export_name = "quench_lane_lane_view_pinned_callee")]
pub(crate) fn lane_view_pinned_callee(
    view: &LaneView,
    own: bool,
) -> (
    Option<std::rc::Rc<crate::compiled::PublishedLaneMethod>>,
    Option<std::rc::Rc<crate::compiled::LaneMethod>>,
) {
    view.pinned_callee(own)
}
const _: [fn(&LaneView, bool) -> (
    Option<std::rc::Rc<crate::compiled::PublishedLaneMethod>>,
    Option<std::rc::Rc<crate::compiled::LaneMethod>>,
); 2] = [lane_view_pinned_callee, crate::compiled::lane_interface::lane_view_pinned_callee];

/// `LaneView::own_field_hint`: the own-field hint of the record at `pc`.
#[unsafe(export_name = "quench_lane_lane_view_own_field_hint")]
pub(crate) fn lane_view_own_field_hint(view: &LaneView, pc: usize) -> Option<u32> {
    view.own_field_hint(pc)
}
const _: [fn(&LaneView, usize) -> Option<u32>; 2] =
    [lane_view_own_field_hint, crate::compiled::lane_interface::lane_view_own_field_hint];

/// `LoopSite::function`: the function the loop site belongs to.
#[unsafe(export_name = "quench_lane_loop_site_function")]
pub(crate) fn loop_site_function(site: &LoopSite) -> u32 {
    site.function()
}
const _: [fn(&LoopSite) -> u32; 2] = [loop_site_function, crate::compiled::lane_interface::loop_site_function];

/// `ScriptCallTarget::context_words`: the environment and capture words a direct call row writes.
#[unsafe(export_name = "quench_lane_target_context_words")]
pub(crate) fn target_context_words(target: &ScriptCallTarget) -> (u64, u64) {
    target.context_words()
}
const _: [fn(&ScriptCallTarget) -> (u64, u64); 2] =
    [target_context_words, crate::compiled::lane_interface::target_context_words];

/// `ScriptCallTarget::constructs`: whether `new` may activate the target.
#[unsafe(export_name = "quench_lane_target_constructs")]
pub(crate) fn target_constructs(target: &ScriptCallTarget) -> bool {
    target.constructs()
}
const _: [fn(&ScriptCallTarget) -> bool; 2] = [target_constructs, crate::compiled::lane_interface::target_constructs];

/// `ScriptCallTarget::forwards`: whether the target keeps the values it was passed for a forwarded `arguments`.
#[unsafe(export_name = "quench_lane_target_forwards")]
pub(crate) fn target_forwards(target: &ScriptCallTarget) -> bool {
    target.forwards()
}
const _: [fn(&ScriptCallTarget) -> bool; 2] = [target_forwards, crate::compiled::lane_interface::target_forwards];

/// `LaneContext::frame`: the VM frame the lane runs, `NO_FRAME` where a job's activations run.
#[unsafe(export_name = "quench_lane_lane_context_frame")]
pub(crate) fn lane_context_frame(cx: &LaneContext) -> usize {
    cx.frame()
}
const _: [fn(&LaneContext) -> usize; 2] = [lane_context_frame, crate::compiled::lane_interface::lane_context_frame];

/// `Vm::region_operand_kinds`: the operand kinds of a region's pcs, resolved once for its function.
#[unsafe(export_name = "quench_lane_region_operand_kinds")]
pub(crate) fn region_operand_kinds(
    vm: &Vm,
    program: ProgramId,
    function: u32,
    pcs: std::ops::RangeInclusive<usize>,
) -> Vec<quench_runtime::vm::engine_types::OperandKinds> {
    vm.region_operand_kinds(program, function, pcs)
}
const _: [fn(&Vm, ProgramId, u32, std::ops::RangeInclusive<usize>) -> Vec<quench_runtime::vm::engine_types::OperandKinds>; 2] =
    [region_operand_kinds, crate::compiled::lane_interface::region_operand_kinds];

/// `Vm::proven_callee`: the closure of `callee` a site proved, as the direct callee it makes.
#[unsafe(export_name = "quench_lane_proven_callee")]
pub(crate) fn proven_callee(
    vm: &Vm,
    program: &ResidualProgram,
    site: (u32, u32),
    callee: u32,
) -> Option<crate::compiled::DirectCallee> {
    vm.proven_callee(program, site, callee)
}
const _: [fn(&Vm, &ResidualProgram, (u32, u32), u32) -> Option<crate::compiled::DirectCallee>; 2] =
    [proven_callee, crate::compiled::lane_interface::proven_callee];

/// `LaneView::optimize_due`: whether the view's body is due an optimizing compile.
#[unsafe(export_name = "quench_lane_lane_view_optimize_due")]
pub(crate) fn lane_view_optimize_due(view: &LaneView) -> bool {
    view.optimize_due()
}
const _: [fn(&LaneView) -> bool; 2] = [lane_view_optimize_due, crate::compiled::lane_interface::lane_view_optimize_due];

/// `LaneView::note_compile_level`: records the compile level a body reached.
#[unsafe(export_name = "quench_lane_lane_view_note_compile_level")]
pub(crate) fn lane_view_note_compile_level(view: &LaneView, quick: bool, ir: usize) {
    view.note_compile_level(quick, ir);
}
const _: [fn(&LaneView, bool, usize); 2] =
    [lane_view_note_compile_level, crate::compiled::lane_interface::lane_view_note_compile_level];

/// `LaneView::note_caller`: notes the caller a callee's view learns of.
#[unsafe(export_name = "quench_lane_lane_view_note_caller")]
pub(crate) fn lane_view_note_caller(view: &LaneView, caller: &LaneView) {
    view.note_caller(caller);
}
const _: [fn(&LaneView, &LaneView); 2] = [lane_view_note_caller, crate::compiled::lane_interface::lane_view_note_caller];

/// `LaneView::loop_work`: the loop work the view's body has done.
#[unsafe(export_name = "quench_lane_lane_view_loop_work")]
pub(crate) fn lane_view_loop_work(view: &LaneView) -> u64 {
    view.loop_work()
}
const _: [fn(&LaneView) -> u64; 2] = [lane_view_loop_work, crate::compiled::lane_interface::lane_view_loop_work];

/// `LaneView::demand_body`: whether the view's body is demanded.
#[unsafe(export_name = "quench_lane_lane_view_demand_body")]
pub(crate) fn lane_view_demand_body(view: &LaneView) -> bool {
    view.demand_body()
}
const _: [fn(&LaneView) -> bool; 2] = [lane_view_demand_body, crate::compiled::lane_interface::lane_view_demand_body];
