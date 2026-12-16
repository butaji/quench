//! Everything the compiled tiers take from the lane (`dispatch_fast`), named once: the step and
//! helper entries a compiled body calls back into, the lane's frame words and contexts, and the
//! lane facts the planners read. No other file under `compiled/` names `dispatch_fast`, so this
//! list is the whole boundary between the two contexts, the seam the crate split cuts along.

use quench_rows::specialization::Specialization;
use quench_runtime::Value;
use quench_runtime::bytecode::{Function, ResidualProgram};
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
pub type StepCallOut = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;
pub type PackedStepCallOut = unsafe extern "C" fn(u64, u64, u64, u64, u64, u64) -> u64;
unsafe extern "C" {
    #[link_name = "quench_lane_body_general_step"]
    pub fn body_general_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_value_step"]
    pub fn body_value_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_vm_operation_step"]
    pub fn vm_operation_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_allocate_step_in_lane"]
    pub fn allocate_step_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_owner_step"]
    pub fn owner_step(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_string_concat"]
    pub fn body_string_concat(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_region_call_in_lane"]
    pub fn region_call_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_call_helper"]
    pub fn body_call_helper(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_construct_helper"]
    pub fn body_construct_helper(vm: u64, residual: u64, context: u64, call_pc: u64) -> u64;
    #[link_name = "quench_lane_body_step_packed_in_lane"]
    pub fn body_step_packed_in_lane(vm: u64, residual: u64, context: u64, call_pc: u64, first: u64, imm: u64) -> u64;
}

// The lane's Rust entries the compiled tiers call, defined in the lane under these symbols.
/// Whether a callee is the function whose view asks for it (`Own`, a recursive call) or another
/// function's body (`Other`): an own callee's published body is not pinned to the caller's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    Own,
    Other,
}

unsafe extern "Rust" {
    #[link_name = "quench_lane_leaf_body_of"]
    pub safe fn leaf_body_of(
        body: &Function,
        code: &quench_runtime::bytecode::ResidualProgram,
        private: &dyn Fn(quench_runtime::bytecode::Atom) -> bool,
    ) -> Option<quench_runtime::vm::engine_types::LeafForm>;
    #[link_name = "quench_lane_in_innermost_frame_of"]
    pub safe fn in_innermost_frame_of(
        cx: *mut LaneContext,
        helper: unsafe fn(*mut ()) -> u64,
        data: *mut (),
    ) -> u64;
    #[link_name = "quench_lane_in_place_value_in_lane"]
    pub safe fn in_place_value_in_lane(
        cx: *mut LaneContext,
        ip: Ip,
        operation: unsafe fn(
            *mut (),
            &mut Vm,
            &quench_runtime::bytecode::ResidualProgram,
        ) -> Result<Value, quench_runtime::vm::error::JsError>,
        data: *mut (),
    ) -> Option<Value>;
    #[link_name = "quench_lane_raised_step_status"]
    pub safe fn raised_step_status(cx: *mut LaneContext, before: Registers, ip: Ip) -> u64;
    #[link_name = "quench_lane_body_locals"]
    pub fn body_locals(cx: *mut (), registers: *mut Value, caller: crate::compiled::lane_types::LocalsOf) -> crate::compiled::lane_types::BodyLocals;
    #[link_name = "quench_lane_context_captures"]
    pub fn context_captures(context: usize, stores: bool) -> Option<((*const Value, usize), bool)>;
    #[link_name = "quench_lane_context_this_in_lane"]
    pub fn context_this_in_lane(context: usize) -> Value;
    #[link_name = "quench_lane_refresh_body_bases"]
    pub fn refresh_body_bases(context: u64);
    #[link_name = "quench_lane_refresh_region_bases_of"]
    pub fn refresh_region_bases_of(context: u64);
    #[link_name = "quench_lane_running_body_in_lane"]
    pub safe fn running_body_in_lane<'a>(cx: *mut LaneContext) -> &'a Function;
    #[link_name = "quench_lane_drop_environment_caches"]
    pub safe fn drop_environment_caches(cx: *mut LaneContext);
    #[link_name = "quench_lane_refuse_direct_calls_in_leaf"]
    pub safe fn refuse_direct_calls_in_leaf(lane_context: *mut (), registers: *mut Value);
    #[link_name = "quench_lane_retire_this_trust"]
    pub safe fn retire_this_trust(vm: &Vm);
    #[link_name = "quench_lane_site_targets_in_lane"]
    pub safe fn site_targets_in_lane(vm: &Vm, view: &LaneView, pc: u32) -> Vec<crate::compiled::CallTarget>;
    #[link_name = "quench_lane_site_has_targets_in_lane"]
    pub safe fn site_has_targets_in_lane(vm: &Vm, view: &LaneView, pc: u32) -> bool;
    #[link_name = "quench_lane_typed_element_kind"]
    pub safe fn typed_element_kind(view: &LaneView, pc: usize) -> Option<TypedArrayKind>;
    #[link_name = "quench_lane_in_place_in_loop"]
    pub safe fn in_place_in_loop(native: Native) -> bool;
    #[link_name = "quench_lane_miss"]
    pub safe fn miss(vm: &Vm, reason: Miss) -> u64;
    #[link_name = "quench_lane_family_admits"]
    pub safe fn family_admits(words: [u64; 2], site: Option<OperandKinds>, fields: Option<&dyn Fn(u16) -> bool>) -> bool;
    #[link_name = "quench_lane_resolve_script_call_target"]
    pub safe fn resolve_script_call_target(vm: &mut Vm, code: &ResidualProgram, callee: Value) -> Option<ScriptCallTarget>;
    #[link_name = "quench_lane_stack_words_in_lane"]
    pub safe fn stack_words_in_lane(vm: &mut Vm, frames: usize) -> LaneStackWords;
    #[link_name = "quench_lane_stack_entry_in_lane"]
    pub safe fn stack_entry_in_lane(vm: &mut Vm, frames: usize) -> LaneStackEntry;
    #[link_name = "quench_lane_stack_storage_in_lane"]
    pub safe fn stack_storage_in_lane(vm: &Vm) -> LaneStackStorage;
    #[link_name = "quench_lane_images_run_in_lane"]
    pub safe fn images_run_in_lane(vm: &Vm) -> bool;
    #[link_name = "quench_lane_deferred_activations_run"]
    pub safe fn deferred_activations_run(vm: &Vm, program: ProgramId) -> bool;
    #[link_name = "quench_lane_recovery_space_inlined"]
    pub safe fn recovery_space_inlined(frames: &[InlinedCall]) -> LaneRecoverySpace;
    #[link_name = "quench_lane_recovery_space_reaching"]
    pub safe fn recovery_space_reaching(space: LaneRecoverySpace, registers: usize) -> LaneRecoverySpace;
    #[link_name = "quench_lane_lane_stack_pop_observed_header"]
    pub safe fn lane_stack_pop_observed_header(stack: &mut LaneStack);
    #[link_name = "quench_lane_lane_stack_native_depth"]
    pub safe fn lane_stack_native_depth(stack: &LaneStack) -> usize;
    #[link_name = "quench_lane_lane_view_entry_cell"]
    pub safe fn lane_view_entry_cell(view: &LaneView) -> usize;
    #[link_name = "quench_lane_lane_view_pinned_callee"]
    pub safe fn lane_view_pinned_callee(view: &LaneView, ownership: Ownership) -> (Option<Rc<PublishedLaneMethod>>, Option<Rc<LaneMethod>>);
    #[link_name = "quench_lane_lane_view_own_field_hint"]
    pub safe fn lane_view_own_field_hint(view: &LaneView, pc: usize) -> Option<u32>;
    #[link_name = "quench_lane_loop_site_function"]
    pub safe fn loop_site_function(site: &LoopSite) -> u32;
    #[link_name = "quench_lane_target_context_words"]
    pub safe fn target_context_words(target: &ScriptCallTarget) -> (u64, u64);
    #[link_name = "quench_lane_target_constructs"]
    pub safe fn target_constructs(target: &ScriptCallTarget) -> bool;
    #[link_name = "quench_lane_target_forwards"]
    pub safe fn target_forwards(target: &ScriptCallTarget) -> bool;
    #[link_name = "quench_lane_lane_context_frame"]
    pub safe fn lane_context_frame(cx: &LaneContext) -> usize;
    #[link_name = "quench_lane_region_operand_specializations"]
    pub safe fn region_operand_specializations(vm: &Vm, program: ProgramId, function: u32, pcs: RangeInclusive<usize>) -> Vec<Specialization>;
    #[link_name = "quench_lane_proven_callee"]
    pub safe fn proven_callee(vm: &Vm, program: &ResidualProgram, site: (u32, u32), callee: u32) -> Option<DirectCallee>;
    #[link_name = "quench_lane_lane_view_optimize_due"]
    pub safe fn lane_view_optimize_due(view: &LaneView) -> bool;
    #[link_name = "quench_lane_lane_view_note_caller"]
    pub safe fn lane_view_note_caller(view: &LaneView, caller: &LaneView);
    #[link_name = "quench_lane_lane_view_loop_work"]
    pub safe fn lane_view_loop_work(view: &LaneView, memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>) -> u64;
    #[link_name = "quench_lane_lane_view_demand_body"]
    pub safe fn lane_view_demand_body(view: &LaneView) -> bool;
}

// The running activation, its frame words, captures and bases.

// Calls: targets, bodies, construct plans and this-trust.

// Facts the planners read from the lane: operand kinds, rows it covers, natives it runs in place.
pub use quench_runtime::vm::engine_types::Miss;

// Types the runtime defines and the lane uses too, named at their home.
pub use quench_runtime::vm::engine_types::{
    LaneRecoverySpace, LaneView, LoopSite, OperandKinds, ScriptCallTarget,
    SkippedForwarder, ThisBinding, WINDOW_LOCALS,
};


/// The lane's `in_innermost_frame` for a one-shot helper (`in_innermost_frame_of`): the helper is
/// monomorphic, its closure state passed as a pointer, so no trait object crosses the lane boundary.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn in_innermost_frame<F: FnOnce() -> u64>(cx: *mut LaneContext, helper: F) -> u64 {
    unsafe fn run<F: FnOnce() -> u64>(state: *mut ()) -> u64 {
        // SAFETY: `state` is the `Option<F>` below, taken once by `in_innermost_frame_of`.
        let helper = unsafe { &mut *state.cast::<Option<F>>() };
        helper.take().map_or(0, |helper| helper())
    }
    let mut helper = Some(helper);
    in_innermost_frame_of(cx, run::<F>, (&raw mut helper).cast())
}

/// The lane's `in_place_in_lane` for a one-shot operation making a value (`in_place_value_in_lane`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn in_place_in_lane<F>(cx: *mut LaneContext, ip: Ip, operation: F) -> Option<Value>
where
    F: FnOnce(&mut Vm, &quench_runtime::bytecode::ResidualProgram) -> Result<Value, quench_runtime::vm::error::JsError>,
{
    unsafe fn run<F>(
        state: *mut (),
        vm: &mut Vm,
        code: &quench_runtime::bytecode::ResidualProgram,
    ) -> Result<Value, quench_runtime::vm::error::JsError>
    where
        F: FnOnce(&mut Vm, &quench_runtime::bytecode::ResidualProgram) -> Result<Value, quench_runtime::vm::error::JsError>,
    {
        // SAFETY: `state` is the `Option<F>` below, taken once by `in_place_value_in_lane`.
        let operation = unsafe { &mut *state.cast::<Option<F>>() };
        operation.take().map_or(Ok(Value::UNDEFINED), |operation| operation(vm, code))
    }
    let mut operation = Some(operation);
    in_place_value_in_lane(cx, ip, run::<F>, (&raw mut operation).cast())
}

/// Every callee the call at `pc` of `view` reached (`site_targets_in_lane`), by its target, the
/// latest first.
pub fn site_targets<'a>(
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
