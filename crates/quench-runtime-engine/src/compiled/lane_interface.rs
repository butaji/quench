//! Everything the compiled tiers take from the lane (`dispatch_fast`), named once: the step and
//! helper entries a compiled body calls back into, the lane's frame words and contexts, and the
//! lane facts the planners read. No other file under `compiled/` names `dispatch_fast`, so this
//! list is the whole boundary between the two contexts, the seam the crate split cuts along.

use quench_runtime::Value;
use quench_runtime::bytecode::{Function, ResidualProgram, WideInstruction};
use quench_runtime::tier_surface::{Native, TypedArrayKind};
use quench_runtime::vm::Vm;
use quench_runtime::vm::ProgramId;
use quench_runtime::vm::engine_types::{Ip, LaneContext, LaneStack, Registers};
use std::ops::RangeInclusive;
use std::rc::Rc;
use crate::compiled::lane_types::{LaneStackEntry, LaneStackStorage, LaneStackWords};
use crate::compiled::{DirectCallee, InlinedCall, LaneMethod, PublishedLaneMethod};

// The compiled body's call-outs into the lane's steps, by address (`lane_helpers`) or called: symbols the
// lane defines (`export_name`) and checks against these signatures, so the two never name each other's code.
pub(crate) type StepCallOut = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;
pub(crate) type PackedStepCallOut = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64;
unsafe extern "C" {
    #[link_name = "quench_lane_body_general_step"]
    pub(crate) fn body_general_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_vm_operation_step"]
    pub(crate) fn vm_operation_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_allocate_step_in_lane"]
    pub(crate) fn allocate_step_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_owner_step"]
    pub(crate) fn owner_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_string_concat"]
    pub(crate) fn body_string_concat(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_region_call_in_lane"]
    pub(crate) fn region_call_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_call_helper"]
    pub(crate) fn body_call_helper(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_construct_helper"]
    pub(crate) fn body_construct_helper(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_step_packed_in_lane"]
    pub(crate) fn body_step_packed_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64, first: u64, imm: u64) -> u64;
}

// The lane's Rust entries the compiled tiers call, defined in the lane under these symbols.
unsafe extern "Rust" {
    #[link_name = "quench_lane_kernel_ran"]
    pub(crate) fn kernel_ran(cx: *mut LaneContext, ip: Ip) -> bool;
    #[link_name = "quench_lane_kernel_beats_rows"]
    pub(crate) safe fn kernel_beats_rows(
        decoded: &[WideInstruction],
        constants: &[Value],
        function: &Function,
        span: (usize, usize),
        live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    ) -> bool;
    #[link_name = "quench_lane_leaf_body_of"]
    pub(crate) safe fn leaf_body_of(
        body: &Function,
        code: &quench_runtime::bytecode::ResidualProgram,
        private: &dyn Fn(quench_runtime::bytecode::Atom) -> bool,
    ) -> Option<quench_runtime::vm::engine_types::LeafForm>;
    #[link_name = "quench_lane_in_innermost_frame_of"]
    pub(crate) safe fn in_innermost_frame_of(cx: *mut LaneContext, helper: &mut dyn FnMut() -> u64) -> u64;
    #[link_name = "quench_lane_in_place_value_in_lane"]
    pub(crate) safe fn in_place_value_in_lane(
        cx: *mut LaneContext,
        ip: Ip,
        operation: &mut dyn FnMut(&mut Vm, &quench_runtime::bytecode::ResidualProgram) -> Result<Value, quench_runtime::vm::error::JsError>,
    ) -> Option<Value>;
    #[link_name = "quench_lane_decided_compare_jump"]
    pub(crate) fn decided_compare_jump(cx: *mut LaneContext, call_pc: u64) -> Option<u64>;
    #[link_name = "quench_lane_raised_step_status"]
    pub(crate) safe fn raised_step_status(cx: *mut LaneContext, before: Registers, ip: Ip) -> u64;
    #[link_name = "quench_lane_activation_value_step"]
    pub(crate) fn activation_value_step(cx: *mut LaneContext, call_pc: u64, record: WideInstruction) -> Option<u64>;
    #[link_name = "quench_lane_body_locals"]
    pub(crate) fn body_locals(cx: *mut (), registers: *mut Value, caller: crate::compiled::lane_types::LocalsOf) -> crate::compiled::lane_types::BodyLocals;
    #[link_name = "quench_lane_context_captures"]
    pub(crate) fn context_captures(context: usize, stores: bool) -> Option<((*const Value, usize), bool)>;
    #[link_name = "quench_lane_context_this_in_lane"]
    pub(crate) fn context_this_in_lane(context: usize) -> Value;
    #[link_name = "quench_lane_refresh_body_bases"]
    pub(crate) fn refresh_body_bases(context: u64);
    #[link_name = "quench_lane_refresh_region_bases_of"]
    pub(crate) fn refresh_region_bases_of(context: u64);
    #[link_name = "quench_lane_running_body_in_lane"]
    pub(crate) safe fn running_body_in_lane<'a>(cx: *mut LaneContext) -> &'a Function;
    #[link_name = "quench_lane_drop_environment_caches"]
    pub(crate) safe fn drop_environment_caches(cx: *mut LaneContext);
    #[link_name = "quench_lane_refuse_direct_calls_in_leaf"]
    pub(crate) safe fn refuse_direct_calls_in_leaf(lane_context: *mut (), registers: *mut Value);
    #[link_name = "quench_lane_retire_this_trust"]
    pub(crate) safe fn retire_this_trust(vm: &Vm);
    #[link_name = "quench_lane_site_targets_in_lane"]
    pub(crate) safe fn site_targets_in_lane(vm: &Vm, view: &LaneView, pc: u32) -> Vec<crate::compiled::CallTarget>;
    #[link_name = "quench_lane_typed_element_kind"]
    pub(crate) safe fn typed_element_kind(view: &LaneView, pc: usize) -> Option<TypedArrayKind>;
    #[link_name = "quench_lane_in_place_in_loop"]
    pub(crate) safe fn in_place_in_loop(native: Native) -> bool;
    #[link_name = "quench_lane_miss"]
    pub(crate) safe fn miss(vm: &Vm, reason: Miss) -> u64;
    #[link_name = "quench_lane_family_admits"]
    pub(crate) safe fn family_admits(words: [u64; 2], site: Option<OperandKinds>, fields: Option<&dyn Fn(u16) -> bool>) -> bool;
    #[link_name = "quench_lane_resolve_script_call_target"]
    pub(crate) safe fn resolve_script_call_target(vm: &mut Vm, code: &ResidualProgram, callee: Value) -> Option<ScriptCallTarget>;
    #[link_name = "quench_lane_stack_words_in_lane"]
    pub(crate) safe fn stack_words_in_lane(vm: &mut Vm, frames: usize) -> LaneStackWords;
    #[link_name = "quench_lane_stack_entry_in_lane"]
    pub(crate) safe fn stack_entry_in_lane(vm: &mut Vm, frames: usize) -> LaneStackEntry;
    #[link_name = "quench_lane_stack_storage_in_lane"]
    pub(crate) safe fn stack_storage_in_lane(vm: &Vm) -> LaneStackStorage;
    #[link_name = "quench_lane_images_run_in_lane"]
    pub(crate) safe fn images_run_in_lane(vm: &Vm) -> bool;
    #[link_name = "quench_lane_deferred_activations_run"]
    pub(crate) safe fn deferred_activations_run(vm: &Vm, program: ProgramId) -> bool;
    #[link_name = "quench_lane_recovery_space_inlined"]
    pub(crate) safe fn recovery_space_inlined(frames: &[InlinedCall]) -> LaneRecoverySpace;
    #[link_name = "quench_lane_recovery_space_reaching"]
    pub(crate) safe fn recovery_space_reaching(space: LaneRecoverySpace, registers: usize) -> LaneRecoverySpace;
    #[link_name = "quench_lane_lane_stack_pop_observed_header"]
    pub(crate) safe fn lane_stack_pop_observed_header(stack: &mut LaneStack);
    #[link_name = "quench_lane_lane_stack_native_depth"]
    pub(crate) safe fn lane_stack_native_depth(stack: &LaneStack) -> usize;
    #[link_name = "quench_lane_lane_view_entry_cell"]
    pub(crate) safe fn lane_view_entry_cell(view: &LaneView) -> usize;
    #[link_name = "quench_lane_lane_view_pinned_callee"]
    pub(crate) safe fn lane_view_pinned_callee(view: &LaneView, own: bool) -> (Option<Rc<PublishedLaneMethod>>, Option<Rc<LaneMethod>>);
    #[link_name = "quench_lane_lane_view_own_field_hint"]
    pub(crate) safe fn lane_view_own_field_hint(view: &LaneView, pc: usize) -> Option<u32>;
    #[link_name = "quench_lane_loop_site_function"]
    pub(crate) safe fn loop_site_function(site: &LoopSite) -> u32;
    #[link_name = "quench_lane_target_context_words"]
    pub(crate) safe fn target_context_words(target: &ScriptCallTarget) -> (u64, u64);
    #[link_name = "quench_lane_target_constructs"]
    pub(crate) safe fn target_constructs(target: &ScriptCallTarget) -> bool;
    #[link_name = "quench_lane_target_forwards"]
    pub(crate) safe fn target_forwards(target: &ScriptCallTarget) -> bool;
    #[link_name = "quench_lane_lane_context_frame"]
    pub(crate) safe fn lane_context_frame(cx: &LaneContext) -> usize;
    #[link_name = "quench_lane_region_operand_kinds"]
    pub(crate) safe fn region_operand_kinds(vm: &Vm, program: ProgramId, function: u32, pcs: RangeInclusive<usize>) -> Vec<OperandKinds>;
    #[link_name = "quench_lane_proven_callee"]
    pub(crate) safe fn proven_callee(vm: &Vm, program: &ResidualProgram, site: (u32, u32), callee: u32) -> Option<DirectCallee>;
    #[link_name = "quench_lane_lane_view_optimize_due"]
    pub(crate) safe fn lane_view_optimize_due(view: &LaneView) -> bool;
    #[link_name = "quench_lane_lane_view_note_compile_level"]
    pub(crate) safe fn lane_view_note_compile_level(view: &LaneView, quick: bool, ir: usize);
    #[link_name = "quench_lane_lane_view_note_caller"]
    pub(crate) safe fn lane_view_note_caller(view: &LaneView, caller: &LaneView);
    #[link_name = "quench_lane_lane_view_loop_work"]
    pub(crate) safe fn lane_view_loop_work(view: &LaneView) -> u64;
    #[link_name = "quench_lane_lane_view_demand_body"]
    pub(crate) safe fn lane_view_demand_body(view: &LaneView) -> bool;
}

// Loop kernels and continuations.

// The running activation, its frame words, captures and bases.

// Calls: targets, bodies, construct plans and this-trust.

// Facts the planners read from the lane: operand kinds, rows it covers, natives it runs in place.
pub(crate) use quench_runtime::vm::engine_types::Miss;

// Types the runtime defines and the lane uses too, named at their home.
pub(crate) use quench_runtime::vm::engine_types::{
    LaneRecoverySpace, LaneView, LoopSite, OperandKinds, ScriptCallTarget,
    SkippedForwarder, ThisBinding, WINDOW_LOCALS,
};


/// The lane's `in_innermost_frame` for a one-shot helper (`in_innermost_frame_of`).
#[inline(always)]
pub(crate) fn in_innermost_frame(cx: *mut LaneContext, helper: impl FnOnce() -> u64) -> u64 {
    let mut helper = Some(helper);
    in_innermost_frame_of(cx, &mut || helper.take().map_or(0, |helper| helper()))
}

/// The lane's `in_place_in_lane` for a one-shot operation making a value (`in_place_value_in_lane`).
#[inline(always)]
pub(crate) fn in_place_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    operation: impl FnOnce(&mut Vm, &quench_runtime::bytecode::ResidualProgram) -> Result<Value, quench_runtime::vm::error::JsError>,
) -> Option<Value> {
    let mut operation = Some(operation);
    in_place_value_in_lane(cx, ip, &mut |vm, code| {
        operation.take().map_or(Ok(Value::UNDEFINED), |operation| operation(vm, code))
    })
}

/// Every callee the call at `pc` of `view` reached (`site_targets_in_lane`), by its target, the
/// latest first.
pub(crate) fn site_targets<'a>(
    vm: &'a Vm,
    view: &LaneView,
    pc: usize,
) -> impl Iterator<Item = ScriptCallTarget> + 'a {
    use crate::compiled_ext_traits::*;
    site_targets_in_lane(vm, view, pc as u32)
        .into_iter()
        .filter(|site| site.through().is_none())
        .filter_map(|site| {
            // SAFETY: as `Vm::script_call_entry`; the entry is copied before anything resolves a target.
            vm.script_call_entry(site.identity()?)
                .map(|target| unsafe { *target })
        })
}
