//! Cranelift-backed compiled tiers for the shared VM.
//!
//! In Ershov's terms the lane's per-instruction semantics have two readings.
//! The lane handlers interpret them; this module is their generating
//! extension: for each instruction it emits the same meaning as Cranelift IR,
//! with every operand the residual already fixes (register numbers,
//! immediates, constants, jump targets, callees) folded in. Running it over a
//! function's residual bytecode is Futamura's first projection, the
//! interpreter specialized to that function; what specialization removes is
//! exactly what the program fixed: dispatch, operand decoding, value tags
//! (i32 and i64 stay unboxed), the register file (registers become SSA
//! variables) and the per-run memory-view resolution.
//!
//! Each operator keeps one semantic authority. Integer operators come from
//! the integer, float and conversion selectors of `quench_runtime::wasm` (an i32
//! operator is its i64 namesake at the narrower width), memory accesses from
//! `MemoryLoad`/`MemoryStore`, traps from `WasmTrap`. A function compiles only
//! when every instruction it can reach has a compiled denotation and every
//! function it calls compiles; anything else stays interpreted, so the mode
//! never changes behavior, only speed. Compiled code never allocates or
//! collects itself and holds no heap roots: values cross its boundary in
//! their Wasm encoding, a trap leaves as a status that becomes the
//! interpreter's `WasmTrap`, and an imported call is a callout through which
//! the VM makes the call exactly as the interpreter would (`import_callout`).

use crate::dispatch_fast::{frame_word, set_frame_word};
use crate::engine_prelude::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
use cranelift_codegen::ir::{self, InstBuilder, MemFlagsData, Signature, UserFuncName, types};
#[cfg(test)]
use cranelift_frontend::FunctionBuilderContext;
use cranelift_frontend::{FunctionBuilder, Variable};
use quench_runtime::bytecode::{
    ControlFlowLayout, FieldLookup, Function, Operand, ResidualProgram, WideInstruction,
};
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
use std::rc::Rc;
use tier_policy::Tiers;

/// The staged decode of a record, from the staged meaning module (which also answers `performed`).
pub(crate) use quench_runtime::staged::meaning::decoded;

/// The staged operation a record makes apart from how its result completes the frame (its result
/// flags), with no constants or sites resolved (`Operation::decode_completed`): what a tier that
/// completes the result itself asks instead of naming the opcode.
#[inline]
pub(crate) fn decoded_completed(
    instruction: impl std::borrow::Borrow<quench_runtime::bytecode::WideInstruction>,
) -> Option<quench_runtime::staged::Operation<(), ()>> {
    quench_runtime::staged::Operation::decode_completed(
        *instruction.borrow(),
        quench_runtime::staged::DecodeContext::EMPTY,
    )
    .map(|(operation, _)| operation)
}

/// What an instruction means to the compiled tiers, classified from the shared decode (`staged/meaning_compiled.rs`).
#[path = "compiled/meaning_compiled.rs"]
pub(crate) mod meaning_compiled;
#[path = "compiled/slow_paths.rs"]
pub(crate) mod slow_paths;

pub(crate) mod call_signature;
pub(crate) mod entry_protocol;
pub(crate) mod exit_protocol;
pub(crate) mod fallback_sites;
#[path = "compiled/osr_loop.rs"]
pub(crate) mod osr_loop;
pub(crate) mod region_lend;
pub(crate) use exit_protocol::{ExitTable, RegionRun};
pub(crate) mod base_body;
pub(crate) mod base_region;
pub mod osr_compile;
pub(crate) mod osr_lane;
pub(crate) use base_body::image_body;
pub(crate) mod base_rows;
pub(crate) mod stencil_run;
pub(crate) use lane_facts::bind_callees as bind_region_callees;
#[cfg(feature = "jit")]
pub(crate) use osr_compile::compile_osr_region;
pub(crate) use osr_compile::{
    CallCode, OsrCompile, OsrOnline, PendingOsrRegion, RegionCalls, RegionStart, start_osr_region,
};
use quench_runtime::typed_ir;
pub(crate) use region_facts::ElementViews;
pub(crate) use region_facts::{inlines_in_loop, inlines_in_loop_call, native_method_call};
use stencil_run::Crossing;

#[path = "compiled/facts.rs"]
pub(crate) mod facts;
pub use quench_runtime::vm::tier_policy;
#[path = "compiled/region_facts.rs"]
pub(crate) mod region_facts;
#[cfg(test)]
pub(crate) mod stable_fact_tests;
pub(crate) use region_facts::RelocKind;
pub(crate) mod admission;
pub(crate) mod declared_checks;
#[path = "compiled/emit_machine.rs"]
pub(crate) mod emit_machine;
#[path = "compiled/lane_sites.rs"]
pub(crate) mod lane_sites;
#[path = "compiled/lane_unit.rs"]
pub(crate) mod lane_unit;
#[cfg(all(test, feature = "aot"))]
#[path = "compiled/lane_unit_polymorphic_tests.rs"]
pub(crate) mod lane_unit_polymorphic_tests;
#[path = "compiled/ahead_images.rs"]
pub(crate) mod ahead_images;
#[path = "compiled/entry_cell.rs"]
pub(crate) mod entry_cell;
#[path = "compiled/lane_compile.rs"]
pub(crate) mod lane_compile;
#[path = "compiled/lane_method.rs"]
pub(crate) mod lane_method;
#[path = "compiled/site_posterior.rs"]
pub(crate) mod site_posterior;
pub use ahead_images::AheadImages;
pub use ahead_images::{AHEAD_BUILD_ID, AHEAD_BUILD_ID_PREFIX, ahead_program_fingerprint};
#[path = "compiled/lane_body_abi.rs"]
pub(crate) mod lane_body_abi;
use lane_body_abi::{BodyEntry, BodyReturn};
pub(crate) mod checks_certificate;
#[path = "compiled/lane_facts.rs"]
pub(crate) mod lane_facts;
#[path = "compiled/loop_model.rs"]
pub(crate) mod loop_model;
#[path = "compiled/loop_tier_up.rs"]
pub(crate) mod loop_tier_up;
#[path = "compiled/tier_model.rs"]
pub(crate) mod tier_model;
pub(crate) use lane_compile::{LaneBodyOutcome, LaneBodyWork, PendingLaneMethod};
pub(crate) mod indirect_profile;
pub(crate) mod instance_context;
#[path = "compiled/wasm_callable.rs"]
pub(crate) mod wasm_callable;
pub(crate) mod wasm_growth;
pub(crate) mod wasm_instance_stage;
#[path = "compiled/wasm_stage.rs"]
pub(crate) mod wasm_stage;
pub use instance_context::{InstanceContext, InstanceRecord, NativeRoots};
pub(crate) mod wasm_call_stage;
pub(crate) mod wasm_flow_stage;
pub(crate) mod wasm_gc_allocate;
pub(crate) mod wasm_gc_stage;
#[cfg(test)]
pub(crate) mod wasm_global_tests;
pub(crate) mod wasm_memory_stage;
pub(crate) mod wasm_table_ops_stage;
pub(crate) mod wasm_table_stage;
use self::wasm_gc_allocate::allocating_reads;
pub(crate) mod body_views;
pub(crate) mod plan_report;
pub(crate) mod wasm_catch;
pub(crate) mod wasm_exception_stage;
pub(crate) mod wasm_gc_callout;
pub(crate) mod wasm_instance_switch;
pub(crate) mod wasm_roots;
pub(crate) mod wasm_simd_stage;
// The one stitcher every b-jit family places its rows through.
pub(crate) mod stitcher;
// `--b-jit` enters a module's functions through their stitched rows (`stitched_entry`).
pub(crate) mod wasm_specializer;
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_stitch;
// An AOT image's Wasm functions: their stitched rows, planned from the module's declarations.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_image;
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(crate) mod wasm_world;
use quench_runtime::vm::specializer::Specializer as _;
use wasm_specializer::{WasmResidual, WasmSpecializer, WasmTierChoice};
pub(crate) mod wasm_call_vm;
/// The b-jit's Wasm codes equal the runtime's values (compile-time checks only).
pub(crate) mod wasm_codes_check;
pub(crate) use lane_unit::{CallTarget, CalleeBinding, InlinedCall};
/// `emit` with its guards exempt from the forced-deopt switch: the status dispatch of a call
/// protocol is no speculation (`forced_miss::exempt`).
#[inline(always)]
fn unforced<T>(emit: impl FnOnce() -> T) -> T {
    #[cfg(test)]
    return forced_miss::exempt(emit);
    #[cfg(not(test))]
    emit()
}
/// The forced-deopt switch (R26): a test arms the Nth guard `emit_js_guard` emits on this
/// thread, which then always leaves through its exit; tests compile on the running thread.
#[cfg(test)]
#[path = "compiled/forced_miss.rs"]
pub(crate) mod forced_miss;
/// The closed-world projection: staged rows over an AOT image's Static facts.
pub mod closed;
pub mod closed_code;
pub mod closed_math;
pub(crate) mod object_slots;
pub(crate) mod regions;
pub(crate) use object_slots::NativeFieldLoad;
pub(crate) mod code_heap;
pub(crate) mod residuals;
pub(crate) use code_heap::CodeMemory;
#[path = "compiled/direct_call.rs"]
pub(crate) mod direct_call;
pub(crate) mod direct_callee;
pub(crate) use direct_callee::{DirectCallee, DirectCandidates, frames_window, window_width};
pub(crate) mod lane_body_run;
#[path = "compiled/lane_storage.rs"]
pub(crate) mod lane_storage;
pub(crate) use lane_body_run::{BodyRun, CALLEE_ACTIVATION_PENDING, NO_PENDING_ACTIVATIONS};
#[path = "compiled/constructions.rs"]
pub(crate) mod constructions;
#[path = "compiled/frameless.rs"]
pub(crate) mod frameless;
pub(crate) mod function_binding;
#[path = "compiled/general_elements.rs"]
pub(crate) mod general_elements;
pub(crate) mod general_store;
use direct_call::direct_call;
pub(crate) mod eager;
#[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")))]
pub(crate) mod guard_aarch64;
#[cfg(feature = "native-execution")]
pub(crate) mod semantic_stop;
pub(crate) use eager::compile_eager_native;
#[cfg(unix)]
#[path = "compiled/fault_handler.rs"]
pub(crate) mod fault_handler;

// The Wasm compiler and its driver, one file per stage.
mod wasm_analysis;
mod wasm_build;
mod wasm_callouts;
pub(crate) use wasm_callouts::*;
mod wasm_compile;
use wasm_compile::*;
mod wasm_context;
pub use wasm_context::*;
mod wasm_control_flow;
mod wasm_driver;
pub use wasm_driver::*;
mod wasm_emitter;
pub(crate) use wasm_emitter::*;
mod wasm_entries;
pub(crate) use wasm_entries::*;
mod wasm_jit_modes;
pub(crate) use wasm_jit_modes::*;
mod wasm_offers;
pub use wasm_offers::*;
mod wasm_plan;
pub(crate) use wasm_plan::*;
mod wasm_program;
pub use wasm_program::*;
mod wasm_reference_callouts;
use wasm_reference_callouts::*;
mod wasm_threading;
use wasm_threading::*;
mod js_semantic_callouts;
mod wasm_views;
#[cfg(unix)]
pub use fault_handler::NativeFaultHandler;
#[cfg(feature = "native-execution")]
pub use js_semantic_callouts::{js_semantic_callout_with, native_js_operation_entry};
pub(crate) use osr_loop::{
    CALLEE_CAPTURE, FieldReceiver, FieldUse, InlineFrame, InlineGuard, LoopEntry, LoopRegion,
    MethodCalls, Observation, RegionAnalysisFailure, RegionRejection, THIS_CAPTURE,
};
pub(crate) use wasm_views::*;

/// The most records a native function body covers.
const MAX_NATIVE_RECORDS: usize = quench_bjit::call_record::GENERAL_DISPATCH_BLOCKS as usize;
/// Return statuses encode the returning record's PC without colliding with the shared
/// entry's small stop, resume, or trap statuses.
const RETURN_STATUS_BASE: u32 = quench_bjit::call_record::GENERAL_RETURN_STATUS_BASE;
const _: () =
    assert!(MAX_NATIVE_RECORDS as u32 == quench_bjit::call_record::GENERAL_DISPATCH_BLOCKS);

const _: () = assert!(RETURN_STATUS_BASE > TERMINATED_STATUS as u32);
mod field_emit_arrays;
pub(crate) use field_emit_arrays::*;

mod field_emit_lanes;
use field_emit_lanes::*;


mod lane_helpers;
pub(crate) use lane_helpers::*;
pub use lane_helpers::{define_lane_helper_symbols, native_js_lane_helpers};

mod lane_helper_facts;
pub(crate) use lane_helper_facts::*;

mod plan_facts;
pub(crate) use plan_facts::*;

#[path = "compiled/vm_status.rs"]
mod vm_status;
pub use vm_status::*;
#[path = "compiled/osr_entry_points.rs"]
mod osr_entry_points;
pub use osr_entry_points::*;
#[path = "compiled/numeric_runs.rs"]
mod numeric_runs;
pub use numeric_runs::*;
#[path = "compiled/js_entry_calls.rs"]
mod js_entry_calls;
pub use js_entry_calls::*;
#[path = "compiled/js_object_bases.rs"]
mod js_object_bases;
pub use js_object_bases::*;
#[path = "compiled/js_dispatch_entry.rs"]
mod js_dispatch_entry;
pub use js_dispatch_entry::*;
#[path = "compiled/lane_body_context.rs"]
mod lane_body_context;
pub use lane_body_context::*;
#[path = "compiled/lane_method_facts.rs"]
mod lane_method_facts;
pub use lane_method_facts::*;


pub use quench_runtime::vm::engine_types::ExecutionMode;

/// Traps compiled code can raise, by status (index + 1); status 0 is a
/// normal return.
use quench_runtime::wasm::trap::COMPILED_TRAPS as TRAPS;

use crate::compiled::tier_policy::{
    JS_TIER_LANE_ENTRY_RECORDS, MAX_JIT_PROFILED_INDIRECT_TARGETS,
    MAX_JIT_ROOT_BYTECODES_PER_FUNCTION, MAX_JIT_ROOT_CODE_BYTES, MAX_JIT_ROOT_FUNCTIONS,
    MAX_UNROLL_FACTOR, THREAD_BUDGET, UNROLL_BUDGET, WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT,
};
use quench_runtime::vm::engine_types::JIT_NATIVE_ENTRY_SAMPLE_INTERVAL;


pub(crate) use quench_runtime::vm::engine_types::CallContext;

use quench_runtime::vm::engine_types::CallContextFields;

pub(crate) use quench_runtime::vm::engine_types::Raised;

use quench_runtime::vm::engine_types::ReferenceCallSiteCounts;

use quench_runtime::vm::engine_types::ReferenceCallTargetCounts;

pub(crate) use quench_runtime::vm::engine_types::ReferenceCallSiteDiagnostics;

use quench_runtime::vm::engine_types::WasmEntry;

pub(crate) use quench_runtime::vm::engine_types::NativeNumberResult;

pub(crate) use quench_runtime::vm::engine_types::CompiledFunction;

/// A Wasm program's compile (`compile_wasm_program`), the route `jit_routes` installs.
pub(crate) type WasmCompile = fn(
    &Vm,
    ProgramId,
    Value,
    bool,
    Option<usize>,
    bool,
    admission::CompiledUnit,
) -> Option<CompiledProgram>;
pub(crate) use quench_runtime::vm::engine_types::CompiledProgram;

use quench_runtime::vm::engine_types::WasmJitDiagnostics;

fn jit_diagnostics_enabled() -> bool {
    quench_runtime::trace::Channel::WasmJit.on()
}

mod program_counts;
pub use program_counts::*;

mod diagnostics;
use diagnostics::*;


pub(crate) use quench_runtime::vm::engine_types::CompiledOsrRegion;

pub(crate) use quench_runtime::vm::engine_types::EntryStamp;
mod osr_region_ext;
pub use osr_region_ext::*;


mod lane_method_ext;
pub use lane_method_ext::*;

/// Eager publication has no code-cache admission budget: all requested bodies
/// must compile or the whole program fails. Owners release code and operands together.
use quench_runtime::vm::jit_backend::NativeCompileRejection;

pub(crate) use quench_runtime::vm::engine_types::CompiledJsFunction;

pub(crate) use quench_runtime::vm::engine_types::JsNativeStep;

use quench_runtime::vm::engine_types::JsStepDispatch;

pub(crate) use quench_runtime::vm::engine_types::LaneMethod;

pub(crate) use quench_runtime::vm::engine_types::PublishedLaneMethod;

pub(crate) use quench_runtime::vm::engine_types::LaneExit;

/// The status of a lane body whose activation completes: its result word holds the value,
/// and `JsStepDispatch::returned_pc` the record that completes it (`LaneExit::Returned`). It
/// sits below the return statuses and above every small status.
/// The lane body's completion and exception statuses, defined once in `quench_bjit::call_record::LaneStatus`.
/// `Returned`: the activation completes, its result word holds the value and `JsStepDispatch::returned_pc`
/// names the completing record. `Threw`: the exception is in `Vm::lane_raised` and `returned_pc` names the
/// record that raised it (`LaneExit::Threw`), which native callers unwind through.
pub(crate) use quench_bjit::call_record::{LANE_BODY_RETURNED, LANE_BODY_THREW};

/// What a lane body's native call (`dispatch_fast::body_call_helper`) did: completed, with its
/// result in the call's register; missed before any effect, so the body leaves at the call;
/// or left the lane in the callee's activation it made.
/// Termination is terminal: the outer native body must not reconstruct or replay a call.
pub(crate) use quench_bjit::call_record::{
    LANE_CALL_BRANCHED, LANE_CALL_COMPLETED, LANE_CALL_HOLDS, LANE_CALL_LEFT, LANE_CALL_MISSED,
    LANE_CALL_TERMINATED,
};

mod lane_callouts;
pub(crate) use lane_callouts::*;

mod lane_bookkeeping;
pub use lane_bookkeeping::*;

#[inline]
/// Whether a lane body runs on this thread now: its entry's words are the thread's lane frame's
/// (`LaneEntry::residual`), which another body's entry must keep (`Vm::run_nested_lane_method`).
pub(crate) fn body_running_in_lane() -> bool {
    let frame = frame_in_lane();
    // SAFETY: as `frame_in_lane`; the words are read and dropped here.
    unsafe { LaneEntry::of(&(*frame).dispatch) }.residual != 0
}

mod js_step_state;
pub use js_step_state::*;


use quench_runtime::vm::engine_types::StaticJsOperation;

pub use quench_runtime::vm::engine_types::NativeJsOperationEntry;


pub(crate) use quench_bjit::call_record::NATIVE_JS_STOPPED;
#[cfg(feature = "native-execution")]
const JS_NO_STOP_PC: usize = usize::MAX;

mod js_function_ext;
pub use js_function_ext::*;

#[cfg(test)]
thread_local! {
    /// The CLIF of each Wasm body this thread built, by function index, for tests of what the
    /// tier emits.
    static BUILT_BODIES: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

mod region_core;
pub(crate) use region_core::*;

thread_local! {
    /// The context of the compiled call running on this thread, which a
    /// guard fault resumes from.
    static ACTIVE_CONTEXT: std::cell::Cell<*mut CallContext> =
        const { std::cell::Cell::new(std::ptr::null_mut()) };
}

mod guard_setup;
use guard_setup::*;

/// Code alignment for each compiled function.
const FUNCTION_ALIGNMENT: usize = 64;
mod js_tier_methods;
pub use js_tier_methods::*;

mod tier_entry_api;
pub use tier_entry_api::*;

#[cfg(test)]
#[path = "compiled_tests.rs"]
mod tests;

/// The stencils' layout numbers (`quench-bjit/stencils/layout.rs`), mounted once for the layout tests
/// (`base_rows::tests`, `base_region::call_plan::tests`): the file mounts `staged/value_encoding.rs`,
/// whose `#[no_mangle]` static may be defined only once in a crate.
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../quench-bjit/stencils/layout.rs"]
pub(crate) mod stencil_layout;

/// The lane body compile a core record holds type-erased (`LaneBody::Compiling`, `LoopBody::Compiling`).
#[inline]
pub(crate) fn pending_lane(pending: Box<dyn std::any::Any>) -> Box<PendingLaneMethod> {
    pending
        .downcast()
        .unwrap_or_else(|_| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// `pending_lane`, borrowed.
#[inline]
pub(crate) fn pending_lane_ref(pending: &dyn std::any::Any) -> &PendingLaneMethod {
    pending
        .downcast_ref()
        .unwrap_or_else(|| unreachable!("a lane body compile is a `PendingLaneMethod`"))
}

/// The loop region compile a core record holds type-erased (`LoopTier::pending`).
#[inline]
pub(crate) fn pending_osr(pending: Box<dyn std::any::Any>) -> Box<PendingOsrRegion> {
    pending
        .downcast()
        .unwrap_or_else(|_| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}

/// `pending_osr`, borrowed.
#[inline]
pub(crate) fn pending_osr_ref(pending: &dyn std::any::Any) -> &PendingOsrRegion {
    pending
        .downcast_ref()
        .unwrap_or_else(|| unreachable!("a loop region compile is a `PendingOsrRegion`"))
}


