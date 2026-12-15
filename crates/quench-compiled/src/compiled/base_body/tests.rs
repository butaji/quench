use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::base_region::callees::{Callees, InlineBody};
use crate::compiled::base_region::function::{Body, BodySpec, ClassProto, build_body};
use crate::compiled::base_region::{Known, RealmProof, SymbolSite};
use crate::compiled::lane_facts::bind_callees;
use crate::compiled::region_facts::StableFacts;
use crate::compiled::*;
use crate::compiled_ext_traits::*;
use quench_runtime::bytecode::{Atom, FieldLookup, Register, WideInstruction};
use quench_runtime::typed_ir::Type;
use quench_runtime::vm::global_facts::GlobalTable;
use crate::compiled::base_body::lane_methods::{CompiledBaseBodyVm, LaneMethodOps2, LaneMethodOps3};
use crate::compiled::lane_words::{frame_word, set_frame_word};
use crate::compiled_prelude::*;
use crate::compiled_ext_traits::*;
use quench_emit::codegen::entity::{SecondaryMap, packed_option::PackedOption};
use quench_emit::codegen::ir::{MemFlagsData, Signature, UserFuncName};
use quench_runtime::bytecode::{
    ControlFlowLayout, Function, Operand, ResidualProgram, };
use quench_runtime::staged::ConcreteWasm;
use quench_runtime::staged::Stage as _;
use quench_runtime::staged::frame::{CONTEXT_BODY, CONTEXT_THIS};
use quench_runtime::staged::js_step_head::JsStepHead;
use quench_runtime::staged::machine::{
    MachineAccess as _, MachineFlow as _, MachineScalar as _, MachineStage,
};
use quench_runtime::staged::wasm::{Width, integer_binary};
use quench_runtime::staged::wasm_call::Call as WasmCall;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_operation::{Form, Operand as Right, WasmOperation};
use quench_runtime::staged::wasm_step::Step;
use std::ops::{Deref, DerefMut};
use tier_policy::Tiers;
use quench_runtime::staged::meaning::decoded;
use crate::compiled::exit_protocol::{ExitTable, RegionRun};
use crate::compiled::base_body::image_body;
use crate::compiled::lane_facts::bind_callees as bind_region_callees;
use crate::compiled::osr_compile::{
    CallCode, LoopCompile, OsrCompile, PendingOsrRegion, RegionCalls, RegionStart,
    start_osr_region,
};
use quench_runtime::typed_ir;
use crate::compiled::region_facts::ElementViews;
use crate::compiled::region_facts::{inlines_in_loop, inlines_in_loop_call, native_method_call};
use crate::compiled::stencil_run::Crossing;
use quench_runtime::vm::tier_policy;
use crate::compiled::region_facts::RelocKind;
use crate::compiled::ahead_images::AheadImages;
use crate::compiled::ahead_images::{AHEAD_BUILD_ID_PREFIX, ahead_build_id, ahead_program_fingerprint};
use crate::compiled::lane_body_abi::{BodyEntry, BodyReturn};
use crate::compiled::lane_compile::{LaneBodyOutcome, LaneBodyStart};
use crate::compiled::instance_context::{InstanceContext, InstanceRecord, NativeRoots};
use crate::compiled::wasm_gc_allocate::allocating_reads;
use quench_runtime::vm::specializer::Specializer as _;
use crate::compiled::wasm_specializer::{WasmResidual, WasmSpecializer, WasmTierChoice};
use crate::compiled::lane_unit::{CallTarget, CalleeBinding, InlinedCall};
use crate::compiled::object_slots::NativeFieldLoad;
use crate::compiled::code_heap::CodeMemory;
use crate::compiled::direct_callee::{DirectCallee, DirectCandidates, frames_window, window_width};
use crate::compiled::lane_body_run::{BodyRun, CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
use crate::compiled::eager::compile_eager_native;
use crate::compiled::wasm_callouts::*;
use crate::compiled::wasm_compile::*;
use crate::compiled::wasm_context::*;
use crate::compiled::wasm_driver::*;
use crate::compiled::wasm_emitter::*;
use crate::compiled::wasm_entries::*;
use crate::compiled::wasm_jit_modes::*;
use crate::compiled::wasm_offers::*;
use crate::compiled::wasm_plan::*;
use crate::compiled::wasm_program::*;
use crate::compiled::wasm_reference_callouts::*;
use crate::compiled::wasm_threading::*;
use crate::compiled::osr_loop::{
    CALLEE_CAPTURE, FieldReceiver, FieldUse, InlineFrame, InlineGuard, LoopEntry, LoopRegion,
    MethodCalls, Observation, RegionAnalysisFailure, RegionRejection, THIS_CAPTURE,
};
use crate::compiled::wasm_views::*;
use crate::compiled::field_emit_arrays::*;
use crate::compiled::field_emit_lanes::*;
use crate::compiled::lane_helpers::*;
use crate::compiled::lane_helpers::{define_lane_helper_symbols, native_js_lane_helpers};
use crate::compiled::lane_helper_facts::*;
use crate::compiled::plan_facts::*;
use crate::compiled::vm_status::*;
use crate::compiled::osr_entry_points::*;
use crate::compiled::numeric_runs::*;
use crate::compiled::js_entry_calls::*;
use crate::compiled::js_object_bases::*;
use crate::compiled::js_dispatch_entry::native_js_operation_entry_for;
use crate::compiled::js_dispatch_entry::*;
use crate::compiled::lane_body_context::*;
use crate::compiled::lane_method_facts::*;
use crate::compiled::lane_statuses::*;
use crate::compiled::pending_units::*;
use quench_runtime::vm::engine_types::ExecutionMode;
use quench_runtime::wasm::trap::COMPILED_TRAPS as TRAPS;
use crate::compiled::tier_policy::{
    JS_TIER_LANE_ENTRY_RECORDS, MAX_JIT_PROFILED_INDIRECT_TARGETS,
    MAX_JIT_ROOT_BYTECODES_PER_FUNCTION, MAX_JIT_ROOT_CODE_BYTES, MAX_JIT_ROOT_FUNCTIONS,
    MAX_UNROLL_FACTOR, THREAD_BUDGET, UNROLL_BUDGET, WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT,
};
use quench_runtime::vm::engine_types::JIT_NATIVE_ENTRY_SAMPLE_INTERVAL;
use quench_runtime::vm::engine_types::CallContext;
use quench_runtime::vm::engine_types::CallContextFields;
use quench_runtime::vm::engine_types::Raised;
use quench_runtime::vm::engine_types::ReferenceCallSiteCounts;
use quench_runtime::vm::engine_types::ReferenceCallTargetCounts;
use quench_runtime::vm::engine_types::ReferenceCallSiteDiagnostics;
use quench_runtime::vm::engine_types::WasmEntry;
use quench_runtime::vm::engine_types::NativeNumberResult;
use quench_runtime::vm::engine_types::CompiledFunction;
use quench_runtime::vm::engine_types::CompiledProgram;
use quench_runtime::vm::engine_types::WasmJitDiagnostics;
use crate::compiled::program_counts::*;
use crate::compiled::diagnostics::*;
use quench_runtime::vm::engine_types::CompiledOsrRegion;
use quench_runtime::vm::engine_types::EntryStamp;
use crate::compiled::osr_region_ext::*;
use crate::compiled::lane_method_ext::*;
use quench_emit::jit_backend::NativeCompileRejection;
use quench_runtime::vm::engine_types::JsNativeStep;
use quench_runtime::vm::engine_types::JsStepDispatch;
use quench_runtime::vm::engine_types::LaneMethod;
use quench_runtime::vm::engine_types::PublishedLaneMethod;
use quench_runtime::vm::engine_types::LaneExit;
use crate::compiled::lane_callouts::*;
use crate::compiled::lane_bookkeeping::*;
use crate::compiled::js_step_state::*;
use quench_runtime::vm::engine_types::StaticJsOperation;
use quench_runtime::vm::engine_types::NativeJsOperationEntry;
use quench_bjit::call_record::NATIVE_JS_STOPPED;
use crate::compiled::region_core::*;
use crate::compiled::guard_setup::*;
use crate::compiled::js_tier_methods::*;
use crate::compiled::tier_entry_api::*;

use crate::compiled_ext_traits::*;
use crate::test_oracle::{Expect, Run, Tier, assert_tier_agrees_after};
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::tier_events::Event;
use quench_runtime::{Engine, DepthCap};
#[path = "tests/field_and_property_access.rs"]
mod field_and_property_access;

#[path = "tests/inlined.rs"]
pub mod inlined;
#[path = "tests/returns.rs"]
pub mod returns;
/// What a program prints, run in the interpreter and under `--b-jit`, and the runs of lane bodies
/// the second made (all, and those that completed their activation).
pub fn run_both(source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_in(DepthCap::B_JIT, source)
}

/// `run_both` with the compiled run under `mode`.
pub fn run_in(mode: DepthCap, source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_after(mode, &[], source)
}

/// `run_in` of `source` after the global scripts `scripts` (source and name) ran in the same realm: what they declare
/// is retained in the realm's records when `source` runs. The oracle has the tiers agree and engage; the printed lines
/// come twice, as the two runs share them.
pub fn run_after(
    mode: DepthCap,
    scripts: &[(&str, &str)],
    source: &str,
) -> (Vec<String>, Vec<String>, [usize; 2]) {
    let tier = if mode == DepthCap::U_JIT {
        Tier::UJit
    } else {
        Tier::BJit
    };
    let run = assert_tier_agrees_after(scripts, source, tier, Expect::ENGAGED);
    let runs = [Event::Entered, Event::Returned].map(|event| run.events.count(event) as usize);
    (run.outcome.printed.clone(), run.outcome.printed, runs)
}

/// Whether the b-jit ran the hot loop of `run` whole as a region: a top-level loop runs as a region
/// that inlines its small callees (the tiering design), so their bodies need not run at all; it
/// was entered and no run of it left.
pub fn ran_whole_in_a_region(run: &Run) -> bool {
    run.events.count(Event::OsrEntered) > 0
        && run.events.count(Event::OsrLeft) == 0
        && run.events.leaves() == 0
}

/// Runs `source` and checks that every activation the tier ran completed in it: the interpreter's
/// output, no leave, and enough work to show the tier ran: bodies that ran many times, or the
/// driving loop as a region that inlined the callees and never left (`ran_whole_in_a_region`).
fn assert_bodies_never_leave(source: &str) {
    let run = assert_tier_agrees_after(&[], source, Tier::BJit, Expect::ENGAGED);
    let [runs, returns] = [Event::Entered, Event::Returned].map(|event| run.events.count(event));
    assert_eq!(returns, runs, "a body run left: {:?}", run.events);
    assert!(
        runs > 100 || ran_whole_in_a_region(&run),
        "neither did bodies run (only {runs}) nor a region run the loop whole: {:?}",
        run.events
    );
}

#[path = "tests/loops.rs"]
mod loops;
#[path = "tests/calls.rs"]
mod calls;
#[path = "tests/values.rs"]
mod values;
#[path = "tests/handlers.rs"]
mod handlers;
#[path = "tests/scopes_classes.rs"]
mod scopes_classes;
#[path = "tests/realms_globals.rs"]
mod realms_globals;
