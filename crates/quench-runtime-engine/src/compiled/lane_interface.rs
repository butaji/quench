//! Everything the compiled tiers take from the lane (`dispatch_fast`), named once: the step and
//! helper entries a compiled body calls back into, the lane's frame words and contexts, and the
//! lane facts the planners read. No other file under `compiled/` names `dispatch_fast`, so this
//! list is the whole boundary between the two contexts, the seam the crate split cuts along.

// The compiled body's call-outs into the lane's steps, by address (`lane_helpers`).
pub(crate) use crate::dispatch_fast::vm_steps::{decided_compare_jump, raised_step_status};
pub(crate) use crate::dispatch_fast::{
    allocate_step_in_lane, body_call_helper, body_general_step, body_construct_helper, body_step_packed_in_lane,
    body_string_concat, owner_step, region_call_in_lane, vm_operation_step,
};
pub(crate) use crate::dispatch_fast::value_steps::activation_value_step;

// The running activation, its frame words, captures and bases.
pub(crate) use crate::dispatch_fast::native_frames::in_innermost_frame;
pub(crate) use crate::dispatch_fast::{
    BodyLocals, CAPTURE_STORES, LaneStackEntry, LaneStackStorage, LaneStackWords, LocalsOf,
    body_locals, capture_reads, capture_stores, capture_view, context_captures,
    context_this_in_lane, frame_word, refresh_body_bases, refresh_region_bases_of,
    region_payload_in_lane, running_body_in_lane, running_function_in_lane, set_frame_word, vm,
};
pub(crate) use crate::dispatch_fast::handler_edges::drop_environment_caches;

// Loop kernels and continuations.
pub(crate) use crate::dispatch_fast::loop_kernel::{LoopKernel, enter_kernel, kernel_at};
pub(crate) use crate::dispatch_fast::{LoopContinuation, RETIRED_HEADER};

// Calls: targets, bodies, construct plans and this-trust.
pub(crate) use crate::dispatch_fast::body_forms::BodyCall;
pub(crate) use crate::dispatch_fast::call_body_forms::leaf_body;
pub(crate) use crate::dispatch_fast::construct_plan::holding_construct_plan;
pub(crate) use crate::dispatch_fast::{
    body_tier_in_lane, entry_fill, refuse_direct_calls_in_leaf, retire_this_trust,
    site_targets_in_lane,
};

// Facts the planners read from the lane: operand kinds, rows it covers, natives it runs in place.
pub(crate) use crate::dispatch_fast::family_helpers::{admits as family_admits, covers as family_covers};
pub(crate) use crate::dispatch_fast::int_kinds::speculation_allowed;
pub(crate) use crate::dispatch_fast::lane_body_stats::{Miss, miss};
pub(crate) use crate::dispatch_fast::operand_feedback::OperandClass;
pub(crate) use crate::dispatch_fast::{
    direct_memory, direct_memory_and_guard, fields_fit_in_lane, in_place_in_lane, in_place_in_loop,
    memory_register, typed_element_kind,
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
