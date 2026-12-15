//! The import prelude of the compiled tiers' bodies and tests: the paths more than one of them imports
//! unchanged. A file takes them with `use crate::compiled::prelude::*;` and keeps its own imports; a name
//! imported `as _` stays in its file, since an underscore import is not glob-importable.

#[cfg(feature = "test-support")]
pub(crate) use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
#[cfg(feature = "test-support")]
pub(crate) use cranelift_codegen::ir::{MemFlagsData, Signature, UserFuncName};
#[cfg(feature = "test-support")]
pub(crate) use cranelift_codegen::ir::{self, types};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::ahead_images::AheadImages;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::ahead_images::{AHEAD_BUILD_ID_PREFIX, ahead_build_id, ahead_program_fingerprint};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::base_body::image_body;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::code_heap::CodeMemory;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::diagnostics::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::direct_callee::{DirectCallee, DirectCandidates, frames_window, window_width};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::eager::compile_eager_native;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::exit_protocol::{ExitTable, RegionRun};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::field_emit_arrays::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::field_emit_lanes::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::guard_setup::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::instance_context::{InstanceContext, InstanceRecord, NativeRoots};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_dispatch_entry::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_dispatch_entry::native_js_operation_entry_for;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_entry_calls::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_object_bases::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_step_state::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::js_tier_methods::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_body_abi::{BodyEntry, BodyReturn};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_body_context::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_body_run::{BodyRun, CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_bookkeeping::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_callouts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_compile::{LaneBodyOutcome, LaneBodyStart};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_facts::bind_callees as bind_region_callees;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_helper_facts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_helpers::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_helpers::{define_lane_helper_symbols, native_js_lane_helpers};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_method_ext::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_method_facts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_statuses::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_unit::{CallTarget, CalleeBinding, InlinedCall};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::lane_words::{frame_word, set_frame_word};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::numeric_runs::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::osr_compile::{CallCode, LoopCompile, OsrCompile, PendingOsrRegion, RegionCalls, RegionStart, start_osr_region};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::osr_entry_points::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::osr_loop::{CALLEE_CAPTURE, FieldReceiver, FieldUse, InlineFrame, InlineGuard, LoopEntry, LoopRegion, MethodCalls, Observation, RegionAnalysisFailure, RegionRejection, THIS_CAPTURE};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::osr_region_ext::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::pending_units::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::plan_facts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::program_counts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::region_core::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::region_facts::ElementViews;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::region_facts::RelocKind;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::region_facts::{inlines_in_loop, inlines_in_loop_call, native_method_call};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::stencil_run::Crossing;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::tier_entry_api::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::tier_policy::{JS_TIER_LANE_ENTRY_RECORDS, MAX_JIT_PROFILED_INDIRECT_TARGETS, MAX_JIT_ROOT_BYTECODES_PER_FUNCTION, MAX_JIT_ROOT_CODE_BYTES, MAX_JIT_ROOT_FUNCTIONS, MAX_UNROLL_FACTOR, THREAD_BUDGET, UNROLL_BUDGET, WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::vm_status::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_callouts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_compile::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_context::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_driver::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_emitter::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_entries::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_gc_allocate::allocating_reads;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_jit_modes::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_offers::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_plan::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_program::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_reference_callouts::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_specializer::{WasmResidual, WasmSpecializer, WasmTierChoice};
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_threading::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled::wasm_views::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled_ext_traits::*;
#[cfg(feature = "test-support")]
pub(crate) use crate::compiled_prelude::*;
#[cfg(feature = "test-support")]
pub(crate) use quench_bjit::call_record::NATIVE_JS_STOPPED;
#[cfg(feature = "test-support")]
pub(crate) use quench_emit::jit_backend::NativeCompileRejection;
#[cfg(feature = "test-support")]
pub(crate) use quench_emit::{Builder, FunctionBuilderContext, Variable};
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::bytecode::{ControlFlowLayout, FieldLookup, Function, Operand, ResidualProgram, WideInstruction};
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::ConcreteWasm;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::frame::{CONTEXT_BODY, CONTEXT_THIS};
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::js_step_head::JsStepHead;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::meaning::decoded;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::wasm::{Width, integer_binary};
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::wasm_call::Call as WasmCall;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::wasm_flow::Flow;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::wasm_operation::{Form, Operand as Right, WasmOperation};
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::staged::wasm_step::Step;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::typed_ir;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::CallContext;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::CallContextFields;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::CompiledFunction;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::CompiledOsrRegion;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::CompiledProgram;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::EntryStamp;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::ExecutionMode;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::JIT_NATIVE_ENTRY_SAMPLE_INTERVAL;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::JsNativeStep;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::JsStepDispatch;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::LaneExit;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::LaneMethod;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::NativeJsOperationEntry;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::NativeNumberResult;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::PublishedLaneMethod;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::Raised;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::ReferenceCallSiteCounts;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::ReferenceCallSiteDiagnostics;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::ReferenceCallTargetCounts;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::StaticJsOperation;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::WasmEntry;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::engine_types::WasmJitDiagnostics;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::vm::tier_policy;
#[cfg(feature = "test-support")]
pub(crate) use quench_runtime::wasm::trap::COMPILED_TRAPS as TRAPS;
#[cfg(feature = "test-support")]
pub(crate) use std::ops::{Deref, DerefMut};
#[cfg(feature = "test-support")]
pub(crate) use std::rc::Rc;
#[cfg(feature = "test-support")]
pub(crate) use tier_policy::Tiers;
