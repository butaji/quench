//! The interpreter's lane handlers (`dispatch_fast`) and the compiled tiers (`compiled`,
//! `js_compiled`): a layer crate above the VM core (`quench_runtime::vm::layer_hooks`).
//! They hold most of the runtime's generated code, so they build in their own crate.
#![deny(warnings)]
// Without the base JIT the compiled tiers are unreachable: an image of static support interprets.
#![cfg_attr(
    not(feature = "jit"),
    allow(dead_code, unused_imports, unused_variables, unused_mut)
)]
#![allow(private_interfaces, private_bounds)]
#![feature(rust_preserve_none_cc)]
#![cfg_attr(quench_lane_tail_calls, feature(explicit_tail_calls))]
#![cfg_attr(quench_lane_tail_calls, allow(incomplete_features))]
#![feature(thread_local)]
#![feature(stmt_expr_attributes)]

pub(crate) mod ahead_runner;
/// This build's stamp, which ahead images are checked against.
#[cfg(not(quench_check))]
mod build_id;
// The compiled tiers live below the lane in their own crate; their modules keep their paths here.
#[cfg(feature = "jit")]
pub use quench_compiled::regexp_native;
pub use quench_compiled::{
    aot_image, compiled, compiled_ext_traits, compiled_prelude, js_compiled, lifted,
    native_object, native_program, symbol_words,
};
pub mod dispatch_fast;
pub(crate) mod engine_calls;
pub(crate) mod engine_calls2;
pub(crate) mod jit_routes;
/// Links the intl layer's entry points the core names into the test binary.
#[cfg(test)]
extern crate quench_runtime_intl;
/// Links the stencil tables the b-jit reads into the test binary.
#[cfg(test)]
extern crate quench_stencils;
/// The core's staged forms, at the path the stencil layout files the tests mount name them by.
#[cfg(test)]
pub(crate) use quench_runtime::staged;
/// The binary64 fields those layout files read, mounted as the stencils mount them (`facade.rs`).
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../quench-runtime/src/float_layout.rs"]
pub(crate) mod float_layout;
/// The core's tests that run programs, which need the engine linked (`core_tests`).
#[cfg(test)]
mod core_tests;
/// The compiled tiers' tests (`quench-compiled` builds no test binary: its tests run programs
/// through the lane, so they build here).
#[cfg(test)]
mod compiled_unit_tests;
/// The differential oracle the engine's tier tests run a program through.
#[cfg(test)]
pub(crate) mod test_oracle;


/// What every layer module sees: the VM core, the layer's modules and its extension traits.
#[allow(unused_imports)]
pub(crate) mod engine_prelude {
    pub use crate::compiled_prelude::*;
    pub use crate::dispatch_fast;
    pub use crate::dispatch_fast::DispatchFastVm;
    pub use crate::dispatch_fast::DispatchFastVm2;
    pub use crate::dispatch_fast::DispatchFastVm3;
    pub use crate::dispatch_fast::DispatchFastVm4;
    pub use crate::dispatch_fast::DispatchFastVm6;
    pub use crate::dispatch_fast::DispatchFastVm7;
    pub use crate::dispatch_fast::closure_targets::DispatchFastClosureTargetsVm;
    pub use crate::dispatch_fast::generator_yields::DispatchFastGeneratorYieldsVm;
    pub use crate::dispatch_fast::in_place_natives::DispatchFastInPlaceNativesVm;
    pub use crate::dispatch_fast::lane_roots::DispatchFastLaneRootsVm;
    pub use crate::dispatch_fast::lane_stack_trace::DispatchFastLaneStackTraceVm;
    pub use crate::dispatch_fast::mapped_windows::DispatchFastMappedWindowsVm;
    pub use crate::dispatch_fast::native_frames::DispatchFastNativeFramesVm;
    pub use crate::dispatch_fast::on_demand_metadata::DispatchFastOnDemandMetadataVm;
    pub use crate::dispatch_fast::proven_callees::DispatchFastProvenCalleesVm;
    pub use crate::dispatch_fast::proxy_traps::DispatchFastProxyTrapsVm;
    pub use crate::dispatch_fast::scoped_names::DispatchFastScopedNamesVm;
    pub use crate::dispatch_fast::setters::DispatchFastSettersVm;
    pub use crate::dispatch_fast::window_owner::DispatchFastWindowOwnerVm;
    pub use crate::dispatch_fast::with_scopes::DispatchFastWithScopesVm;
}


/// Every extension trait of the engine, which each engine module imports: the methods the
/// engine adds to the core's types read as inherent ones.
#[allow(unused_imports)]
pub(crate) mod ext_traits {
    pub use crate::compiled_ext_traits::*;
    pub use crate::dispatch_fast::activations::ActivationOps1 as _;
    pub use crate::dispatch_fast::activations::ActivationOps2 as _;
    pub use crate::dispatch_fast::activations::ActivationOps3 as _;
    pub use crate::dispatch_fast::lane_views::ActivationShapeOps1 as _;
    pub use crate::compiled::lane_methods::AdmissionOps1 as _;
    pub use crate::dispatch_fast::prepared_callbacks::CallbackTrampolineOps1 as _;
    pub use crate::dispatch_fast::activations::CompletionOps1 as _;
    pub use crate::dispatch_fast::call_target_resolution::DispatchFastCallTargets as _;
    pub use crate::dispatch_fast::native_callbacks::DispatchFastNativeCallbacks as _;
    pub use crate::dispatch_fast::script_call_entries::DispatchFastScriptCalls as _;
    pub use crate::dispatch_fast::stack_access::DispatchFastStackAccess as _;
    pub use crate::dispatch_fast::loop_continuation::DispatchFastVm as _;
    pub use crate::dispatch_fast::lane_entry::DispatchFastVm2 as _;
    pub use crate::dispatch_fast::lane_plan_report::DispatchFastVm3 as _;
    pub use crate::dispatch_fast::native_call_misses::DispatchFastVm4 as _;
    pub use crate::dispatch_fast::lane_runs::DispatchFastVm6 as _;
    pub use crate::dispatch_fast::callback_runs::DispatchFastVm7 as _;
    pub use crate::dispatch_fast::handler_table::ForOfTestOps1 as _;
    pub use crate::dispatch_fast::lane_records::IndirectSlotOps1 as _;
    pub use crate::dispatch_fast::lane_records::LaneInstructionOps1 as _;
    pub use crate::dispatch_fast::lane_views::LaneRecoverySpaceOps1 as _;
    pub use crate::dispatch_fast::lane_stack_storage::LaneStackOps1 as _;
    pub use crate::dispatch_fast::lane_stack_frames::LaneStackOps2 as _;
    pub use crate::dispatch_fast::lane_records::LaneViewOps1 as _;
    pub use crate::dispatch_fast::lane_views::LaneViewOps2 as _;
    pub use crate::dispatch_fast::lane_records::LoopSiteOps1 as _;
    pub use crate::dispatch_fast::lane_records::LoopSiteOps2 as _;
    pub use crate::dispatch_fast::memo_leaves::MemoLeafOps1 as _;
    pub use crate::dispatch_fast::memo_leaves::MemoReadOps1 as _;
    pub use crate::dispatch_fast::registers::MemoryViewOps1 as _;
    pub use crate::dispatch_fast::prepared_callbacks::PreparedEntryOps1 as _;
    pub use crate::dispatch_fast::prepared_callbacks::PreparedShapeOps1 as _;
    pub use crate::dispatch_fast::prepared_callbacks::PreparedShapeOps2 as _;
    pub use crate::dispatch_fast::registers::RegistersOps1 as _;
    pub use crate::dispatch_fast::script_call_target_tables::ScriptCallTargetOps1 as _;
    pub use crate::dispatch_fast::script_call_target_tables::ScriptCallTargetOps2 as _;
    pub use crate::dispatch_fast::script_call_target_tables::ScriptTargetsOps1 as _;
    pub use crate::dispatch_fast::registers::SlotOps1 as _;
    pub use crate::dispatch_fast::body_tier_in_lane::LaneViewOpsX1 as _;
    pub use crate::dispatch_fast::body_tier_in_lane::specialize::LaneViewSpecializeOps as _;
    pub use crate::compiled::lane_methods::CallEntryOps1 as _;
    pub use crate::dispatch_fast::call_entry::CallEntryOps2 as _;
    pub use crate::dispatch_fast::call_entry::CallEntryOps3 as _;
    pub use crate::dispatch_fast::closure_targets::DispatchFastClosureTargetsVm as _;
    pub use crate::dispatch_fast::construct_plan::ConstructPlanOps1 as _;
    pub use crate::dispatch_fast::construct_plan::nested::ConstructPlanOps2 as _;
    pub use crate::dispatch_fast::construct_plan::nested::NestedFieldOps1 as _;
    pub use crate::dispatch_fast::frame_walk::LaneStackOps5 as _;
    pub use crate::dispatch_fast::generator_windows::ActivationOps4 as _;
    pub use crate::dispatch_fast::generator_windows::ActivationViewOps2 as _;
    pub use crate::dispatch_fast::generator_windows::LaneStackOps8 as _;
    pub use crate::dispatch_fast::generator_windows::WindowPlanOps1 as _;
    pub use crate::dispatch_fast::generator_yields::DispatchFastGeneratorYieldsVm as _;
    pub use crate::dispatch_fast::in_place_natives::DispatchFastInPlaceNativesVm as _;
    pub use crate::dispatch_fast::lane_body_stats::LaneBodyStatsOps1 as _;
    pub use crate::dispatch_fast::lane_eval::LaneStackOps10 as _;
    pub use crate::dispatch_fast::lane_frames::ActivationViewOps1 as _;
    pub use crate::dispatch_fast::lane_frames::LaneStackOps3 as _;
    pub use crate::dispatch_fast::lane_frames::SideOps1 as _;
    pub use crate::dispatch_fast::lane_frames::SidePayloadOps1 as _;
    pub use crate::dispatch_fast::lane_roots::DispatchFastLaneRootsVm as _;
    pub use crate::dispatch_fast::lane_roots::LaneContextOps1 as _;
    pub use crate::dispatch_fast::lane_roots::LaneRootOps1 as _;
    pub use crate::dispatch_fast::lane_stack_growth::LaneStackOps4 as _;
    pub use crate::dispatch_fast::lane_stack_trace::DispatchFastLaneStackTraceVm as _;
    pub use crate::dispatch_fast::lane_trace::LaneStackOps12 as _;
    pub use crate::dispatch_fast::loop_body::LoopBodyOps1 as _;
    pub use crate::dispatch_fast::loop_body::LoopBodyOps2 as _;
    pub use crate::dispatch_fast::loop_body::LoopSiteOps3 as _;
    pub use crate::dispatch_fast::loop_runs::LoopSiteRunsOps as _;
    pub use crate::dispatch_fast::loop_tier::LoopTierOps1 as _;
    pub use crate::dispatch_fast::mapped_windows::DispatchFastMappedWindowsVm as _;
    pub use crate::dispatch_fast::native_frames::DispatchFastNativeFramesVm as _;
    pub use crate::dispatch_fast::native_frames::LaneStackOps6 as _;
    pub use crate::dispatch_fast::on_demand_metadata::DispatchFastOnDemandMetadataVm as _;
    pub use crate::dispatch_fast::operand_feedback::OperandFeedbackVm as _;
    pub use crate::dispatch_fast::operand_feedback::OperandKindsOps1 as _;
    pub use crate::dispatch_fast::proven_callees::DispatchFastProvenCalleesVm as _;
    pub use crate::dispatch_fast::proxy_traps::DispatchFastProxyTrapsVm as _;
    pub use crate::dispatch_fast::scoped_names::DispatchFastScopedNamesVm as _;
    pub use crate::dispatch_fast::setters::DispatchFastSettersVm as _;
    pub use crate::dispatch_fast::string_case_filter::StringCaseFilterOps1 as _;
    pub use crate::dispatch_fast::string_case_filter::derivation::StringCaseFilterOpsX3 as _;
    pub use crate::dispatch_fast::this_binding::ThisBindingOps1 as _;
    pub use crate::dispatch_fast::vector_region::VectorRegionOps1 as _;
    pub use crate::dispatch_fast::window_owner::DispatchFastWindowOwnerVm as _;
    pub use crate::dispatch_fast::with_scopes::DispatchFastWithScopesVm as _;
    pub use crate::dispatch_fast::with_scopes::LaneStackOps7 as _;
}

/// What the executable and tools call: native object emission for AOT images, the image bundle,
/// and the native fault handler.
pub mod api {
    pub use crate::compiled::ahead_images::AheadImagesOps1;
    /// The closed-world projection of an AOT image (`compiled::closed`).
    pub use crate::compiled::closed;
    /// What the closed projection's driver may emit besides the rows (`compiled::closed_code`).
    pub use crate::compiled::closed_code;
    pub use crate::compiled::fault_handler::NativeFaultHandlerOps1;
    pub use crate::jit_routes::{
        JitLaneRow, LANE_ROW_GROUP, install_all_lane_rows, install_lane_fusion, install_lane_rows,
        lane_rows,
    };
    pub use crate::native_object::{
        LeafSplicer, NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE, NativeCode, NativeData,
        NativeDataAddress, NativeFunction, NativeFunctionAddress, NativeJsModule, NativeReloc,
        Temperature, emit_native_module, emit_native_module_for, emit_native_module_with_sites,
        emit_native_object, lower_native_js_module, lower_native_js_module_for,
    };
    pub use crate::native_program::NativeJsProgramOps1;
    /// The native search of a residual image's hot regexp programs (`regexp_native::enable_measured`).
    #[cfg(feature = "jit")]
    pub use crate::regexp_native::enable_measured as enable_native_regexp;
}
