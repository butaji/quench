//! Everything the compiled tiers take from the lane (`dispatch_fast`), named once: the step and
//! helper entries a compiled body calls back into, the lane's frame words and contexts, and the
//! lane facts the planners read. No other file under `compiled/` names `dispatch_fast`, so this
//! list is the whole boundary between the two contexts, the seam the crate split cuts along.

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
pub(crate) use crate::dispatch_fast::vm_steps::{decided_compare_jump, raised_step_status};
pub(crate) use crate::dispatch_fast::value_steps::activation_value_step;

// The running activation, its frame words, captures and bases.
pub(crate) use crate::dispatch_fast::native_frames::in_innermost_frame;
pub(crate) use crate::dispatch_fast::{
    body_locals, context_captures,
    context_this_in_lane, refresh_body_bases, refresh_region_bases_of,
    running_body_in_lane, running_function_in_lane, };
pub(crate) use crate::dispatch_fast::handler_edges::drop_environment_caches;

// Loop kernels and continuations.
pub(crate) use crate::dispatch_fast::loop_kernel::{LoopKernel, enter_kernel, kernel_at};

// Calls: targets, bodies, construct plans and this-trust.
pub(crate) use crate::dispatch_fast::call_body_forms::leaf_body;
pub(crate) use crate::dispatch_fast::{
    body_tier_in_lane, refuse_direct_calls_in_leaf, retire_this_trust,
    site_targets_in_lane,
};

// Facts the planners read from the lane: operand kinds, rows it covers, natives it runs in place.
pub(crate) use crate::dispatch_fast::family_helpers::admits as family_admits;
pub(crate) use crate::dispatch_fast::lane_body_stats::{Miss, miss};
pub(crate) use crate::dispatch_fast::{
    in_place_in_lane, in_place_in_loop,
    typed_element_kind,
};

// Types the runtime defines and the lane uses too, named at their home.
pub(crate) use quench_runtime::vm::engine_types::{
    LaneRecoverySpace, LaneView, LoopSite, OperandKinds, RegionDecline, ScriptCallTarget,
    SkippedForwarder, ThisBinding, WINDOW_LOCALS,
};

/// The lane's extension traits whose methods the compiled tiers call (`compiled_ext_traits`).
#[allow(unused_imports)]
pub(crate) mod traits {
    pub(crate) use crate::dispatch_fast::AdmissionOps1 as _;
    pub(crate) use crate::dispatch_fast::DispatchFastScriptCalls as _;
    pub(crate) use crate::dispatch_fast::DispatchFastStackAccess as _;
    pub(crate) use crate::dispatch_fast::DispatchFastVm2 as _;
    pub(crate) use crate::dispatch_fast::LaneRecoverySpaceOps1 as _;
    pub(crate) use crate::dispatch_fast::LaneStackOps2 as _;
    pub(crate) use crate::dispatch_fast::LaneViewOps2 as _;
    pub(crate) use crate::dispatch_fast::LoopSiteOps1 as _;
    pub(crate) use crate::dispatch_fast::LoopSiteOps2 as _;
    pub(crate) use crate::dispatch_fast::ScriptCallTargetOps1 as _;
    pub(crate) use crate::dispatch_fast::body_tier_in_lane::LaneViewOpsX1 as _;
    pub(crate) use crate::dispatch_fast::call_entry::CallEntryOps1 as _;
    pub(crate) use crate::dispatch_fast::lane_frames::LaneStackOps3 as _;
    pub(crate) use crate::dispatch_fast::lane_roots::LaneContextOps1 as _;
    pub(crate) use crate::dispatch_fast::loop_kernel::LoopKernelOps1 as _;
    pub(crate) use crate::dispatch_fast::operand_feedback::OperandFeedbackVm as _;
    pub(crate) use crate::dispatch_fast::operand_feedback::OperandKindsOps1 as _;
    pub(crate) use crate::dispatch_fast::proven_callees::DispatchFastProvenCalleesVm as _;
}
