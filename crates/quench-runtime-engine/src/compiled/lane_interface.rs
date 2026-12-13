//! Everything the compiled tiers take from the lane (`dispatch_fast`), named once: the step and
//! helper entries a compiled body calls back into, the lane's frame words and contexts, and the
//! lane facts the planners read. No other file under `compiled/` names `dispatch_fast`, so this
//! list is the whole boundary between the two contexts, the seam the crate split cuts along.

use quench_runtime::Value;
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::tier_surface::{Native, TypedArrayKind};
use quench_runtime::vm::Vm;
use quench_runtime::vm::engine_types::{Ip, LaneContext, Registers};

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
    #[link_name = "quench_lane_body_tier_site_targets"]
    pub(crate) safe fn body_tier_site_targets(vm: &Vm, view: &LaneView, pc: usize) -> Vec<ScriptCallTarget>;
    #[link_name = "quench_lane_typed_element_kind"]
    pub(crate) safe fn typed_element_kind(view: &LaneView, pc: usize) -> Option<TypedArrayKind>;
    #[link_name = "quench_lane_in_place_in_loop"]
    pub(crate) safe fn in_place_in_loop(native: Native) -> bool;
    #[link_name = "quench_lane_miss"]
    pub(crate) safe fn miss(vm: &Vm, reason: Miss) -> u64;
    #[link_name = "quench_lane_family_admits"]
    pub(crate) safe fn family_admits(words: [u64; 2], site: Option<OperandKinds>, fields: Option<&dyn Fn(u16) -> bool>) -> bool;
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
