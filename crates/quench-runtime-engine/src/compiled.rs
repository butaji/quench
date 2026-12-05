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
#[cfg(test)]
use cranelift_codegen::ir::condcodes::IntCC;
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
#[path = "compiled/lane_allocations.rs"]
pub(crate) mod lane_allocations;
#[path = "compiled/lane_sites.rs"]
pub(crate) mod lane_sites;
#[path = "compiled/lane_unit.rs"]
pub(crate) mod lane_unit;
#[cfg(all(test, feature = "aot"))]
#[path = "compiled/lane_unit_polymorphic_tests.rs"]
pub(crate) mod lane_unit_polymorphic_tests;
use lane_allocations::{
    binary_in_lane, collection_lookup_in_lane, compiled_new_object, concat_pair_in_lane,
    flatten_string_in_lane, lane_new_regexp, new_array_in_lane, new_closure_in_lane,
    new_concat_in_lane, new_const_array_in_lane, new_object_literal_in_lane,
    new_object_pair_in_lane, new_template_in_lane, scalar_native_in_lane,
};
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
pub(crate) mod forced_miss {
    use std::cell::Cell;
    thread_local! {
        static STATE: Cell<(Option<usize>, usize)> = const { Cell::new((None, 0)) };
        static EXEMPT: Cell<bool> = const { Cell::new(false) };
    }
    /// Runs `emit`, whose guards are not deopt points: they dispatch on a status the code
    /// already holds, which no speculation could make fail, so they are neither counted nor forced.
    pub(crate) fn exempt<T>(emit: impl FnOnce() -> T) -> T {
        let outer = EXEMPT.replace(true);
        let result = emit();
        EXEMPT.set(outer);
        result
    }
    /// Counts guards from zero; `Some(n)` forces the nth, `None` only counts.
    pub(crate) fn arm(forced: Option<usize>) {
        STATE.with(|state| state.set((forced, 0)));
    }
    /// Guards emitted since `arm`.
    pub(crate) fn emitted() -> usize {
        STATE.with(|state| state.get().1)
    }
    pub(crate) fn next() -> bool {
        if EXEMPT.get() {
            return false;
        }
        STATE.with(|state| {
            let (forced, count) = state.get();
            state.set((forced, count + 1));
            forced == Some(count)
        })
    }
}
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
use function_binding::{admitted_function_binding_in_lane, function_binding_in_lane};
pub(crate) mod general_store;
use direct_call::direct_call;
pub(crate) mod eager;
pub(crate) mod frozen;
#[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")))]
pub(crate) mod guard_aarch64;
#[cfg(feature = "native-execution")]
pub(crate) mod semantic_stop;
pub(crate) use eager::compile_eager_native;
pub(crate) use frozen::ClosedFrozen;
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

unsafe extern "C" fn interrupt_owner_in_lane(context: u64) -> u64 {
    // SAFETY: the running entry binds this owner for its whole native call.
    let context = unsafe { &*(context as *const CallContext) };
    u64::from(
        unsafe { context.interrupt_owner.as_ref() }
            .is_some_and(|owner| owner.exclusive_and_clear()),
    )
}
mod lane_helper_facts;
pub(crate) use lane_helper_facts::*;

pub(crate) use quench_runtime::vm::engine_types::OwnConstant;
mod plan_facts;
pub(crate) use plan_facts::*;

#[quench_macros::ext(CompiledVm)]
impl Vm {
    pub(crate) fn vm_facts(&self) -> VmFacts<'static> {
        let html_dda = self
            .host
            .globals()
            .iter()
            .any(|global| global.capability == quench_runtime::host::CapabilityId::IsHTMLDDA);
        VmFacts {
            html_dda,
            diagnostics: self.programs.js_jit_diagnostics_enabled(),
            tiers: self.programs.tiers(),
            online: None,
            frozen: false,
            frozen_fields: None,
            frozen_constants: None,
            held_atoms: None,
            construct_plans: None,
            closed: None,
            proven_entry: false,
            this_trusted: self.this_trust.get() == 1,
        }
    }
}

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

/// The status of a callout that raised: the VM's error (or panic) waits in
/// the context.
const RAISED_STATUS: i64 = TRAPS.len() as i64 + 1;
const TERMINATED_STATUS: i64 = quench_bjit::call_record::TERMINATED_STATUS as i64;
const _: () = assert!(
    TERMINATED_STATUS == RAISED_STATUS + 1,
    "the stencils' terminated status follows the raised one"
);

fn trap_status(trap: quench_runtime::WasmTrap) -> i64 {
    i64::from(
        trap.compiled_status()
            .expect("compiled code raises only listed traps"),
    )
}

/// Stack compiled code may use below its entry before a call traps as
/// exhausted; the interpreter's own guards bound the remainder.
const COMPILED_STACK_BUDGET: usize = 512 * 1024;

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

/// Counts a lane-ABI region's run of `region` that ended in `run`, `lent` the payload, in the VM's tier events.
fn note_osr_run(
    events: &quench_runtime::vm::tier_events::TierEvents,
    run: &RegionRun,
    region: &LoopRegion,
    lent: bool,
) {
    use quench_runtime::vm::tier_events::Event;
    let inlined = !run.nested && matches!(run.exit, LaneExit::Inlined { .. });
    for (event, happened) in [
        (Event::OsrLent, lent),
        (Event::OsrExited, run.left(region)),
        (Event::OsrInlined, inlined),
    ] {
        if happened {
            events.record(event);
        }
    }
}

pub(crate) use quench_runtime::vm::engine_types::CompiledOsrRegion;

pub(crate) use quench_runtime::vm::engine_types::EntryStamp;
mod osr_region_ext;
pub use osr_region_ext::*;

/// Analyze a loop candidate through the shared region compiler's OSR mode.
/// Analyze a loop candidate and preserve the function PC that blocked admission.
pub(crate) fn analyze_osr_region_detailed(
    function: &Function,
    decoded: &[WideInstruction],
    constants: &[quench_runtime::value::Value],
    sites: &[quench_runtime::bytecode::FieldSite],
    live: Option<&std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
    header: u32,
    backedge: u32,
    method_calls: MethodCalls,
    native_call: &dyn Fn(usize) -> bool,
) -> Result<LoopRegion, RegionAnalysisFailure> {
    osr_loop::region(
        function,
        decoded,
        constants,
        sites,
        live,
        header,
        backedge,
        method_calls,
        native_call,
    )
}

/// Whether the loop tier compiles regions under `policy`: `admission::may_compile` for a region.
pub(crate) fn loop_tier_compiles(policy: quench_runtime::MemoryPolicy) -> bool {
    admission::specialize(admission::UnitRequest {
        kind: admission::UnitKind::Region(policy),
        facts: Default::default(),
    })
    .compiled()
    .is_some()
}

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

/// Ends the lane run this thread's frame is bound to (`BodyRunContext::bind_run`), as a VM's programs
/// drop (`ProgramStore`): its words read as no run and no body running, so the next entry, whichever
/// VM takes the old one's addresses, binds its run and rereads the bases (`refresh_object_bases`).
#[unsafe(no_mangle)]
fn quench_engine_end_lane_run() {
    LANE_FRAME.with(|frame| {
        // SAFETY: as `frame_in_lane`; no lane body runs while a VM's programs drop.
        if let Some(frame) = unsafe { &mut *frame.get() } {
            let dispatch = &mut frame.dispatch;
            (
                dispatch.vm,
                dispatch.residual,
                dispatch.field_entries,
                dispatch.bases_vm,
            ) = (0, 0, 0, 0);
        }
    });
}
const _: quench_runtime::vm::layer_hooks::signatures::end_lane_run = quench_engine_end_lane_run;

fn frame_in_lane() -> *mut BodyRunContext {
    let frame = LANE_FRAME.with(std::cell::UnsafeCell::get);
    // SAFETY: the frame is reached only through this pointer, on its thread, and no
    // reference into it outlives the statement that makes it.
    unsafe { (*frame).get_or_insert_with(BodyRunContext::new) as *mut BodyRunContext }
}
mod js_step_state;
pub use js_step_state::*;

#[quench_macros::ext(JsStepDispatchOps1)]
impl JsStepDispatch {
    /// Construct and consume one owned activation in the entry's scope. The
    /// large dispatch does not cross an optional aggregate-return boundary.
    #[cfg(feature = "native-execution")]
    #[inline(always)]
    fn with<R>(
        vm: &mut Vm,
        program_id: ProgramId,
        frame: usize,
        start_pc: usize,
        allow_inline_calls: bool,
        views: bool,
        run: impl FnOnce(&mut Self, &mut Vm) -> R,
    ) -> Option<R> {
        let function = vm.frames[frame].function;
        Self::with_function(
            vm,
            program_id,
            (frame, function),
            start_pc,
            allow_inline_calls,
            views,
            run,
        )
    }

    /// `with` for `function` of `program_id`, which runs above VM frame `frame`: a frameless
    /// activation's function is not its frame's, and may not be of the frame's program.
    /// The program is held as a local for the run: the payload borrows it (`residual`), and
    /// holding it keeps its record from unique-owner release while the dispatch runs. Reentrant
    /// entries own separate payloads, never a VM-local ID in TLS.
    #[inline(always)]
    fn with_function<R>(
        vm: &mut Vm,
        program_id: ProgramId,
        (frame, function): (usize, u32),
        start_pc: usize,
        allow_inline_calls: bool,
        views: bool,
        run: impl FnOnce(&mut Self, &mut Vm) -> R,
    ) -> Option<R> {
        let program = vm.programs.get(program_id)?;
        let mut dispatch = Self::bind_activation(
            vm,
            &program,
            program_id,
            (frame, function),
            start_pc,
            allow_inline_calls,
        )?;
        if views {
            dispatch.refresh_heap_bases(vm, &program);
        }
        Some(run(&mut dispatch, vm))
    }

    /// The dispatch of `function` of `program_id` over VM frame `frame`'s register file and
    /// locals, its body read from `program`, with the receiver the activation starts with.
    fn bind_activation(
        vm: &mut Vm,
        program: &Rc<ResidualProgram>,
        program_id: ProgramId,
        (frame, function): (usize, u32),
        start_pc: usize,
        allow_inline_calls: bool,
    ) -> Option<Self> {
        let body = program.function_get(function as usize)? as *const _;
        let vm_word = vm as *mut Vm as usize;
        let activation = &mut vm.frames[frame];
        let dispatch = JsStepDispatch {
            head: JsStepHead {
                native_locals: activation.locals.as_mut_ptr(),
                local_count: activation.locals.len(),
                vm: vm_word,
                residual: Rc::as_ptr(program) as usize,
                ..JsStepDispatch::idle().head
            },
            program_id,
            frame,
            allow_inline_calls,
            start_pc,
            native_registers: activation.registers.as_mut_ptr(),
            register_count: activation.registers.len(),
            body,
            ..JsStepDispatch::idle()
        };
        dispatch.seed_receiver(&vm.frames[frame]);
        Some(dispatch)
    }

    /// Writes the receiver an activation of `frame` starts with into its register file's header:
    /// `this` once the prologue has initialized it (`Vm::call_this_value`), else `DELETED`, at
    /// which a body's `LoadThis` leaves.
    fn seed_receiver(&self, frame: &Frame) {
        let this = if frame.fixed_this {
            frame.this
        } else {
            Value::DELETED
        };
        // SAFETY: the activation's register file is live for this run, and its header is its own.
        unsafe { set_frame_word(self.native_registers, CONTEXT_THIS, this.to_bits()) };
    }
}

#[cfg(feature = "native-execution")]
fn js_native_frame_storage_unchanged(frame: &Frame, dispatch: &JsStepDispatch) -> bool {
    frame.registers.len() == dispatch.register_count
        && frame.registers.as_ptr() == dispatch.native_registers
        && frame.locals.len() == dispatch.local_count
        && frame.locals.as_ptr() == dispatch.native_locals
}

#[cfg(feature = "native-execution")]
enum JsCalloutStep {
    Continue(usize),
    Stop(JsNativeStep),
}

use quench_runtime::vm::engine_types::StaticJsOperation;

pub use quench_runtime::vm::engine_types::NativeJsOperationEntry;

/// Resolve a compiler opcode identity to its derived semantic helper. The opcode
/// inventory generates this mapping; linked entries never dispatch an opcode.
#[cfg(feature = "native-execution")]
pub fn native_js_operation_entry_for(opcode: usize) -> Option<NativeJsOperationEntry> {
    Op::from_index(opcode).map(Op::native_semantic_entry)
}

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

/// Bind the activation's stable interrupt capability. The pointer is invariant;
/// the byte it addresses remains atomic and must be read at every safepoint.
fn native_interrupt_pointer(
    builder: &mut FunctionBuilder<'_>,
    context: ir::Value,
    fault_poll: bool,
) -> ir::Value {
    let offset = if fault_poll {
        std::mem::offset_of!(CallContext, head.poll_start) as i32
    } else {
        CONTEXT_INTERRUPT
    };
    object_slots::emit(builder).raw_load(
        quench_runtime::staged::machine::Lane::I64,
        invariant(),
        context,
        offset,
    )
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
/// Runs numeric body `entry` on `arguments`, the window whose first slots are the call's
/// Values, under `interrupt`; the body proves each a Number once.
fn run_numeric_entry(
    entry: BodyEntry,
    arguments: *const u64,
    interrupt: &quench_runtime::ExecutionInterrupt,
    poll_page: Option<(usize, usize)>,
) -> BodyReturn {
    let flag = poll_page.map_or_else(
        || std::ptr::from_ref(interrupt.attention_flag()),
        |(start, _)| start as *const std::sync::atomic::AtomicBool,
    );
    let mut context = CallContext::native_adapter(std::ptr::null_mut(), flag, poll_page);
    context.interrupt_owner = interrupt;
    let descriptor = entry_protocol::EntryDescriptor {
        kind: entry_protocol::EntryKind::Numeric,
        receiver: 0,
        captures: 0,
        registers: arguments,
        entry,
    };
    // SAFETY: the region reads only its parameter slots, which `arguments` holds for the
    // call, and its ABI does not inspect the adapter payload.
    let returned = unsafe { entry_protocol::enter(&mut context, &descriptor) };
    entry_protocol::numeric_result(&descriptor, returned)
}

/// Code alignment for each compiled function.
const FUNCTION_ALIGNMENT: usize = 64;
mod js_tier_methods;
pub use js_tier_methods::*;

/// The installed body a direct call of `function_id` enters: promoted, and of `params`
/// parameters. Any other tier state, or a body of another arity, declines the call.
fn direct_entry_body(
    programs: &quench_runtime::vm::program_store::ProgramStore,
    program_id: ProgramId,
    function_id: u32,
    params: usize,
) -> Option<&CompiledJsFunction> {
    let compiled = match programs.js_tier_ref(program_id, function_id)? {
        quench_runtime::vm::program_store::JsTierState::Compiled(compiled) => compiled.as_ref(),
        _ => return None,
    };
    (compiled.params() == params).then_some(compiled)
}

/// The `Return` that ends `body`, where it ends in one: its PC and the register it returns.
fn terminal_return(
    body: &quench_runtime::bytecode::Function,
) -> Option<(usize, quench_runtime::bytecode::Register)> {
    let return_pc = body.code.len().checked_sub(1)?;
    let terminal = body.code.get(return_pc)?.as_wide();
    meaning_compiled::is_return(terminal).then_some((return_pc, terminal.register_a()))
}

#[quench_macros::ext(CompiledVm4)]
impl Vm {
    /// Try the per-function JavaScript tier at an already-initialized frame's
    /// entry. A guard miss leaves the frame untouched so the interpreter can
    /// run from the same bytecode PC.
    pub(crate) fn js_jit_at_entry(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        // The Cranelift tiers' gate (`UnitKind::Entry`) comes before any entry is counted.
        let Some(unit) = admission::specialize(admission::UnitRequest {
            kind: admission::UnitKind::Entry,
            facts: admission::UnitFacts::default(),
        })
        .compiled() else {
            return None;
        };
        if program.kind == quench_runtime::bytecode::ProgramKind::Wasm {
            return None;
        }
        let (program_id, function_id) = (entry.program, entry.function);
        let function = program.function_get(function_id as usize)?;
        let tier = self.claimed_entry_tier(program, entry)?;
        let params = usize::from(function.params);
        let arguments = entry.parameters.get(..params)?;
        let numeric = arguments.iter().all(|value| value.as_number().is_some());
        self.programs
            .record_js_jit_entry(program_id, function_id, numeric, function.params);
        let compiled = self.promoted_entry_body((program_id, function_id), tier, numeric, unit)?;
        if compiled.params() != params {
            return None;
        }
        self.programs
            .record_js_jit_native_entry(program_id, function_id);
        let poll_page = self.compiled_poll_page();
        let value = compiled.call(arguments, &self.execution_interrupt, poll_page)?;
        terminal_return(function).map(|(pc, register)| (pc, register, value))
    }

    /// The tier state of `entry`'s function, where a tier may claim the entry. Outer `None`:
    /// the entry is declined here (`decline_unclaimed_entry`), as no tier claims it.
    fn claimed_entry_tier(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<Option<quench_runtime::vm::program_store::JsTierState>> {
        #[cfg(test)]
        if !self.programs.js_entry_specializations_enabled() {
            return None;
        }
        // Most entries are of functions no entry path can claim.
        if !entry.facts.candidate {
            return self.decline_unclaimed_entry(program, entry);
        }
        let tier = self.programs.js_tier(entry.program, entry.function);
        if matches!(
            tier.as_ref(),
            Some(
                quench_runtime::vm::program_store::JsTierState::Unsupported
                    | quench_runtime::vm::program_store::JsTierState::Rejected { .. }
            )
        ) {
            return self.decline_unclaimed_entry(program, entry);
        }
        Some(tier)
    }

    /// Records `entry` as one no tier claims, for the diagnostics, and declines it.
    fn decline_unclaimed_entry<T>(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<T> {
        self.programs.observe_unclaimed_entry(
            program,
            entry.program,
            entry.function,
            &entry.parameters,
        );
        None
    }

    /// The installed body a numeric entry of `(program_id, function_id)` runs, whose tier state is
    /// `tier`. Where the entry runs in the interpreter instead, `None`: a function not yet promoted
    /// is noted for promotion, gated by `unit`.
    fn promoted_entry_body(
        &mut self,
        (program_id, function_id): (ProgramId, u32),
        tier: Option<quench_runtime::vm::program_store::JsTierState>,
        numeric: bool,
        unit: admission::CompiledUnit,
    ) -> Option<Rc<CompiledJsFunction>> {
        match tier {
            Some(quench_runtime::vm::program_store::JsTierState::Compiled(compiled)) => {
                numeric.then_some(compiled)
            }
            Some(
                quench_runtime::vm::program_store::JsTierState::Unsupported
                | quench_runtime::vm::program_store::JsTierState::Rejected { .. },
            ) => None,
            Some(quench_runtime::vm::program_store::JsTierState::Hot { .. })
            | Some(quench_runtime::vm::program_store::JsTierState::PromotionPending)
            | None => {
                // No numeric body compiles at run time: BaseJIT's rows and the residual run it.
                let _ = (
                    self.programs
                        .note_js_function_entry(program_id, function_id, numeric, numeric),
                    unit,
                );
                None
            }
        }
    }

    /// Records a compile for the diagnostics: its time, the installed code's size, and why
    /// nothing was installed.
    fn record_js_tier_compile(
        &mut self,
        program_id: ProgramId,
        function_id: u32,
        started: std::time::Instant,
        installed: Option<&CompiledJsFunction>,
        rejection: Option<&'static str>,
    ) {
        self.programs.record_js_jit_compile(
            program_id,
            function_id,
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            installed.map_or(0, CompiledJsFunction::mapped_bytes),
            installed.is_some(),
            rejection,
        );
    }

    /// The JavaScript tier's direct entry of a plain call of a same-program user function,
    /// before any callee frame is pushed: the general loop's in-loop and known calls and the
    /// lane's frame calls (`frame_call_in_lane`) make it. Only an already-promoted function
    /// enters; its native subset is pure and has a guarded Number ABI. A call that returns
    /// its callee's completion (`returns`) completes its caller, so it and every guard miss
    /// stay on the ordinary frame path.
    pub(crate) fn js_jit_compiled_call(
        &mut self,
        program: &ResidualProgram,
        (program_id, function_id): (ProgramId, u32),
        returns: bool,
        arguments: &[Value],
    ) -> Option<Value> {
        if returns
            || !self.tier_may_run(crate::compiled::admission::Tier::ANY)
            || program_id != self.active_program
            || program.kind == quench_runtime::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        let (programs, interrupt) = (&mut self.programs, &self.execution_interrupt);
        let function = program.function_get(function_id as usize)?;
        let diagnostics = programs.js_jit_diagnostics_enabled();
        let compiled = direct_entry_body(
            programs,
            program_id,
            function_id,
            usize::from(function.params),
        )?;
        let native_result = direct_call(compiled, arguments, interrupt);
        if diagnostics {
            programs.record_js_jit_entry(program_id, function_id, true, function.params);
            programs.record_js_jit_native_entry(program_id, function_id);
        }
        native_result
    }

    /// The direct run of `function`'s compiled body a frameless activation keeps
    /// (`LaneView::tier_direct`): where its body reads only its parameters
    /// (`CompiledJsFunction::direct_callable`) and ends in a `Return`, which its result
    /// completes.
    pub(crate) fn direct_tier_entry(
        &self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
    ) -> Option<DirectTierEntry> {
        let quench_runtime::vm::program_store::JsTierState::Compiled(compiled) =
            self.programs.js_tier_ref(id, function)?
        else {
            return None;
        };
        let body = program.function_get(function as usize)?;
        let params = usize::from(body.params);
        (compiled.params() == params).then_some(())?;
        let (return_pc, return_register) = terminal_return(body)?;
        Some(DirectTierEntry {
            compiled: Rc::downgrade(compiled),
            return_pc,
            return_register,
            function: (id, function),
            params: body.params,
        })
    }

    /// Runs `entry` on a frameless activation's `parameters`, as `js_jit_compiled_call` runs
    /// the body: the `Return` to continue at, its register and the result; `None` where an
    /// argument is no Number the body's guards admit, or the tier retired the artifact.
    pub(crate) fn run_direct_tier_entry(
        &mut self,
        entry: &DirectTierEntry,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        let compiled = entry.compiled.upgrade()?;
        let value = direct_call(&compiled, parameters, &self.execution_interrupt)?;
        let (program, function) = entry.function;
        self.programs
            .record_js_jit_entry(program, function, true, entry.params);
        self.programs.record_js_jit_native_entry(program, function);
        Some((entry.return_pc, entry.return_register, value))
    }
}
mod tier_entry_api;
pub use tier_entry_api::*;

#[cfg(test)]
#[path = "compiled_tests.rs"]
mod tests;

/// The stencils' layout numbers (`quench-bjit/stencils/layout.rs`), mounted once for the layout tests
/// (`base_rows::tests`, `base_region::call_plan::tests`): the file mounts `staged/value_encoding.rs`,
/// whose `#[no_mangle]` static may be defined only once in a crate.
#[cfg(all(test, not(quench_runtime_core)))]
#[allow(dead_code)]
#[path = "../../quench-bjit/stencils/layout.rs"]
pub(crate) mod stencil_layout;

/// Inside the core's test build the core already defines the `staged` files `layout.rs` mounts, so the
/// layout is the core's own copies of the same files, at the names `layout.rs` gives them (the tests
/// read the `layout_offsets` literals).
#[cfg(all(test, quench_runtime_core))]
pub(crate) mod stencil_layout {
    pub(crate) use quench_runtime::staged::layout_offsets::*;
}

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

#[quench_macros::ext(CompiledJsTierInline)]
impl Vm {
    /// Whether any compiled tier may run (`tier_may_run` of every tier), decided once per execution
    /// mode and memory policy rather than at every lane entry.
    #[inline]
    pub(crate) fn tiers_run_in_lanes(&mut self) -> bool {
        match self.lane_tiers_run {
            Some(run) => run,
            None => *self
                .lane_tiers_run
                .insert(self.tier_may_run(crate::compiled::admission::Tier::ANY)),
        }
    }

    /// Whether any of `tiers` runs: compiled execution under a memory policy
    /// that compiles them (`PolicyTiers::js_function_tiers`) and a JIT mode that allows one, in a build whose profiles do not count
    /// interpreted work exactly.
    #[inline]
    pub(crate) fn tier_may_run(&self, tiers: &[crate::compiled::admission::Tier]) -> bool {
        !cfg!(quench_profiled)
            && self.execution_mode == ExecutionMode::Compiled
            && tier_policy::tier_may_run(self.memory_policy(), tiers)
    }

    /// Entry obligations for a selected no-frame callee, before its first effect.
    #[inline(always)]
    pub(super) fn enter_guarded_call(&self) -> Option<quench_runtime::stack::GuestCallGuard> {
        let guard = quench_runtime::stack::GuestCallGuard::enter().ok()?;
        (!self
            .execution_interrupt
            .atomic_flag()
            .load(std::sync::atomic::Ordering::Relaxed))
        .then_some(guard)
    }
}

#[quench_macros::ext(JsStepDispatchInline)]
impl JsStepDispatch {
    /// Object loads, stores and barriers share these bases in lane and general code.
    /// Allocation or collection between native entries may move any of them.
    /// The bases native code reads, as `vm` holds them now. They stand while this VM's record
    /// layout (`Heap::native_layout_epoch`: collections, record blocks, mark blocks), method
    /// cache atom words, typed view directory and slot tracking are as last read, and the
    /// lazily made empty string and unit strings exist: then one pass of compares replaces the
    /// rereads every allocating, call or step helper ends with.
    #[inline]
    pub(super) fn refresh_object_bases(&mut self, vm: &Vm) {
        let layout = vm.heap_reads().native_layout_epoch();
        if self.bases_vm == (vm as *const Vm).addr()
            && self.heap_layout_stands(vm, layout)
            && self.realm_values_stand(vm)
        {
            return;
        }
        self.reread_object_bases(vm);
        (self.layout_seen, self.bases_vm) = (layout, (vm as *const Vm).addr());
    }

    /// Whether the heap layout the bases were read from still stands: the record layout epoch
    /// `layout`, the method cache atoms, the typed view directory, the store watch and the
    /// collection record base.
    #[inline]
    fn heap_layout_stands(&self, vm: &Vm, layout: u64) -> bool {
        let atoms = vm.method_cache_atoms.words();
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        self.layout_seen == layout
            && self.method_cache_atoms == atoms.as_ptr() as usize
            && self.method_cache_atom_words == atoms.len()
            && self.typed_view_directory == directory.addr()
            && self.typed_view_pages == pages
            && self.store_watch == vm.heap_reads().store_watch_word()
            && self.collection_record_base
                == vm
                    .heap_reads()
                    .collection_record_base()
                    .map_or(0, |base| base as usize)
    }

    /// Whether the realm values the bases name still stand: the lazily made empty and unit
    /// strings exist, and the realm's empty object and array prototypes are as read.
    #[inline]
    fn realm_values_stand(&self, vm: &Vm) -> bool {
        self.empty_string != Value::DELETED.to_bits()
            && self.ascii_unit_strings != 0
            && self.empty_object_proto == vm.realm_object_prototype(vm.realm.globals).to_bits()
            && self.empty_array_proto == vm.array_prototype_for_realm(vm.realm.globals).to_bits()
    }

    #[cold]
    #[inline(never)]
    pub(super) fn reread_object_bases(&mut self, vm: &Vm) {
        self.reread_empty_templates(vm);
        self.reread_record_bases(vm);
        let (directory, pages) = vm.heap_reads().typed_view_directory();
        (self.typed_view_directory, self.typed_view_pages) = (directory.addr(), pages);
        self.buffer_relocations = quench_runtime::tier_surface::buffer_relocations_address().addr();
        self.epoch = vm.heap_reads().collection_epoch();
        let (blocks, count) = vm.heap_reads().native_object_mark_blocks();
        (self.object_mark_blocks, self.object_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_function_mark_blocks();
        (self.function_mark_blocks, self.function_mark_block_count) = (blocks as usize, count);
        let (blocks, count) = vm.heap_reads().native_array_mark_blocks();
        (self.array_mark_blocks, self.array_mark_block_count) = (blocks as usize, count);
        self.empty_string = vm.empty_string_word().to_bits();
        self.store_watch = vm.heap_reads().store_watch_word();
        let atoms = vm.method_cache_atoms.words();
        (self.method_cache_atoms, self.method_cache_atom_words) =
            (atoms.as_ptr() as usize, atoms.len());
    }

    /// Rereads the empty object's and array's templates and allocation cursors. Their templates
    /// are dropped with the bases: the next empty allocation's helper makes the object or array
    /// again, which captures the template anew (`capture_empty_object`, `capture_empty_array`).
    fn reread_empty_templates(&mut self, vm: &Vm) {
        self.empty_object_proto = vm.realm_object_prototype(vm.realm.globals).to_bits();
        (self.empty_object_layout, self.empty_object_payload) = (0, 0);
        self.object_cursor = vm.heap_reads().native_object_cursor();
        self.empty_array_proto = vm.array_prototype_for_realm(vm.realm.globals).to_bits();
        (self.empty_array_layout, self.empty_array_payload) = (0, 0);
        self.array_cursor = vm.heap_reads().native_array_cursor();
    }

    /// Rereads the record base of each heap kind and the base of the ASCII unit strings.
    fn reread_record_bases(&mut self, vm: &Vm) {
        self.object_record_base = vm
            .heap_reads()
            .object_record_base()
            .map_or(0, |base| base as usize);
        self.function_record_base = vm
            .heap_reads()
            .function_record_base()
            .map_or(0, |base| base as usize);
        self.array_record_base = vm
            .heap_reads()
            .array_record_base()
            .map_or(0, |base| base as usize);
        self.collection_record_base = vm
            .heap_reads()
            .collection_record_base()
            .map_or(0, |base| base as usize);
        self.string_record_base = vm
            .heap_reads()
            .string_record_base()
            .map_or(0, |base| base as usize);
        self.ascii_unit_strings = vm
            .heap_reads()
            .ascii_unit_strings_base()
            .map_or(0, |base| base as usize);
    }

    /// The run state a region's run leaves, reset to `idle`'s.
    #[inline(always)]
    pub(super) fn reset_region_run(&mut self) {
        self.set_captures_word(0);
        (self.inlined, self.exit_line, self.returned_pc) = (0, 0, 0);
        (
            self.lane_values_top,
            self.lane_values_end,
            self.lane_activations_top,
            self.lane_frames_end,
        ) = (0, 0, 0, 0);
        self.environment_storage = quench_runtime::tier_surface::absent_environment_storage();
        self.outcome = None;
    }

    /// Readies a region's parked dispatch for another run of the activation it was last fully
    /// bound for (`EntryStamp`): its program, frame, register, local and body words, `this` slot
    /// and frame capture view stand (the run binds its captures itself, `osr_lane::bind_captures`).
    /// What the VM may have changed since is bound again: its run storage, the run state, the
    /// bases (a compare-only pass while nothing moved), the program's
    /// field entries (a moved cache table moves them) and the store specialization.
    #[inline]
    pub(super) fn rewarm_region(&mut self, vm: &mut Vm, program_specialized: bool) {
        self.bind_run_storage(vm);
        self.reset_region_run();
        self.refresh_object_bases(vm);
        vm.frameless.bind(self);
        self.field_entries = vm.program_field_entries(self.program_id).unwrap_or(0);
        self.stores_specialized = usize::from(vm.specialized && program_specialized);
    }
}

#[quench_macros::ext(LaneMethodOps1)]
impl LaneMethod {
    pub(crate) fn frame_reach(&self) -> usize {
        self.frame_reach
    }
    #[inline]
    pub(crate) fn recovery_space(&self) -> crate::dispatch_fast::LaneRecoverySpace {
        self.recovery_space
    }
    /// The registers of the function it runs, which an inlined callee's follow.
    pub(crate) fn caller_registers(&self) -> u16 {
        self.caller_registers
    }

    /// Whether its inlined frames' registers are in the activation's register file past the
    /// caller's (`LaneMethod::framed`).
    pub(crate) fn framed(&self) -> bool {
        self.framed
    }

    /// Its type summary, if its lowering made one and its entry cell has not withdrawn it (`lane_region::TypeSummary`).
    pub(crate) fn summary(&self) -> Option<&region_facts::TypeSummary> {
        if self.withdrawn.get() {
            None
        } else {
            self.summary.as_ref()
        }
    }

    /// The entry types its proven entry takes its parameters at, the types a direct caller proves its arguments have
    /// before it calls the proven entry (`call_frames`). Read through this one accessor, which the summary of the
    /// body's parameter types (`TypeSummary`) may come to back.
    pub(crate) fn entry_param_types(&self) -> Option<&[quench_runtime::typed_ir::Type]> {
        self.proven.as_ref().map(|(_, params)| &params[..])
    }

    /// Whether an entry, which costs a few hundred instructions the lane's own run of a
    /// short leaf never pays, has work to amortize it: a loop, an inlined call, or length
    /// (`Tiers::amortizing_instructions`). A short leaf runs in the lane, or inlined.
    pub(crate) fn amortizes_entry(&self) -> bool {
        self.amortizes
    }

    /// Whether a direct caller may call it (`LaneMethod::closed`).
    pub(crate) fn calls_only_natively(&self) -> bool {
        self.closed
    }
}

#[quench_macros::ext(LaneExitOps1)]
impl LaneExit {
    /// The caller PC a leave or completion is at, with a completion's value written to the
    /// register its record names, where a test reads a `Return`'s result.
    #[cfg(test)]
    pub(crate) fn settled(
        self,
        registers: &mut [Value],
        instructions: &[quench_runtime::bytecode::WideInstruction],
    ) -> Option<usize> {
        if let Self::Returned { pc, value } = self {
            registers[usize::from(
                instructions[pc].register_a() & quench_runtime::bytecode::REGISTER_MASK,
            )] = value;
        }
        self.caller_pc()
    }
    #[cfg(test)]
    pub(crate) fn caller_pc(self) -> Option<usize> {
        match self {
            Self::At(pc) | Self::Returned { pc, .. } | Self::Threw { pc } => Some(pc),
            Self::Entry | Self::Stub => Some(0),
            Self::Inlined { .. } | Self::Callee | Self::Terminated => None,
        }
    }
    /// Where the activation resumes: an entry leave at its first record.
    #[inline]
    pub(crate) fn resumed(self) -> Self {
        if self.entered_nothing() {
            Self::At(0)
        } else {
            self
        }
    }
}

/// Direct calls a run nests natively: past them, a call takes the lane's helper path. The
/// machine stack each costs a frame; the bound keeps a native recursion within it.
pub(super) const SHADOW_FRAMES: usize = 64;

/// The words of `JsStepDispatch` one lane body entry owns (`Vm::run_lane_method`).
#[derive(Clone, Copy)]
pub(super) struct LaneEntry {
    pub(super) program_id: ProgramId,
    pub(super) field_entries: usize,
    pub(super) lane_context: usize,
    pub(super) native_registers: *mut Value,
    /// The activation's local slots and their count (`dispatch_fast::body_locals`), which a
    /// body's local rows read through the payload.
    pub(super) native_locals: (*mut Value, usize),
    /// The storage of its environment-owned locals (`JsStepDispatch::environment_storage`).
    pub(super) environment_storage: u64,
    pub(super) residual: usize,
    /// The end of the frames the run may nest, which a nested run narrows and its caller regains.
    pub(super) frames_end: usize,
}

impl LaneEntry {
    #[inline]
    pub(super) fn of(dispatch: &JsStepDispatch) -> Self {
        Self {
            program_id: dispatch.program_id,
            field_entries: dispatch.field_entries,
            lane_context: dispatch.lane_context,
            native_registers: dispatch.native_registers,
            native_locals: (dispatch.native_locals, dispatch.local_count),
            environment_storage: dispatch.environment_storage,
            residual: dispatch.residual,
            frames_end: dispatch.lane_frames_end,
        }
    }

    /// This entry's per-entry words with the run words `dispatch` holds now: its program, field
    /// cache entries and residual.
    pub(super) fn keeping_run_of(self, dispatch: &JsStepDispatch) -> Self {
        Self {
            program_id: dispatch.program_id,
            field_entries: dispatch.field_entries,
            residual: dispatch.residual,
            ..self
        }
    }

    #[inline]
    pub(super) fn install(self, dispatch: &mut JsStepDispatch) {
        dispatch.program_id = self.program_id;
        dispatch.field_entries = self.field_entries;
        dispatch.lane_context = self.lane_context;
        dispatch.native_registers = self.native_registers;
        (dispatch.native_locals, dispatch.local_count) = self.native_locals;
        dispatch.environment_storage = self.environment_storage;
        dispatch.residual = self.residual;
        dispatch.lane_frames_end = self.frames_end;
    }
}

/// The words of the dispatch payload and context that stand for every entry of one lane run: its VM, program, residual,
/// store specialization and lane stack (its values' top word's address), and what follows from them, the field cache
/// entries and the stack's storage addresses (`BodyRunContext::bind_run`). Per entry it writes its lane context
/// (compared only after it is written), its registers and the stack's room.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct LaneRun {
    pub(super) vm: usize,
    pub(super) program_id: ProgramId,
    pub(super) lane_context: usize,
    pub(super) residual: usize,
    pub(super) stores_specialized: usize,
    pub(super) stack: usize,
}

impl LaneRun {
    #[inline]
    pub(super) fn of(dispatch: &JsStepDispatch) -> Self {
        Self {
            vm: dispatch.vm,
            program_id: dispatch.program_id,
            lane_context: dispatch.lane_context,
            residual: dispatch.residual,
            stores_specialized: dispatch.stores_specialized,
            stack: dispatch.lane_values_top,
        }
    }
}

/// The context and payload every lane body on this thread runs with
/// (`Vm::run_lane_method`). Thread facts are set once; each entry writes its own.
pub(super) struct BodyRunContext {
    pub(super) context: CallContext,
    pub(super) dispatch: JsStepDispatch,
    /// The registers of an inlined callee its lane body left inside.
    pub(super) scratch: Vec<Value>,
    /// Whether the running body's entry admitted direct-call frames (`bind_body_entry`): a helper's completed call
    /// binds them again for it (`Vm::rearm_direct_calls`). A nested entry keeps its caller's (`run_nested_lane_method`).
    pub(super) admits_frames: bool,
}

impl BodyRunContext {
    /// Binds the payload and context to `run`'s words, written once per run: a nested entry of the same run
    /// (`Vm::run_nested_lane_method`) and each next entry of the lane's calls find them standing. `field_entries` derives
    /// the program's field cache entries, which stand until the table moves (`Vm::rebind_lane_field_entries`). The run's VM
    /// is bound after it (`JsStepDispatch::bind_lane_storage`), so a VM that is not the last entry's makes a new run. The
    /// native stack's limit is anchored where the run binds: the lane run's frame is at one depth for all its entries (its
    /// calls are activations, not native frames), a deeper run (a native callback's) has its own context and so binds its
    /// own, and the nested entries of one run (`Vm::run_nested_lane_method`) spend the run's budget. The interrupt and the
    /// payload, whose address is the frame's, bind once per interrupt owner. The lane stack's storage addresses (`storage`)
    /// bind with the run: no reallocation moves them.
    /// Whether the entry bound a different run than the last one's.
    #[inline(always)]
    pub(super) fn bind_run(
        &mut self,
        run: LaneRun,
        interrupt: &quench_runtime::ExecutionInterrupt,
        field_entries: impl FnOnce() -> usize,
        storage: impl FnOnce() -> crate::dispatch_fast::LaneStackStorage,
    ) -> bool {
        let owner = std::ptr::from_ref(interrupt);
        // The lane context is the entry's own activation, written by every entry; the other
        // words stand for the whole run.
        self.dispatch.lane_context = run.lane_context;
        let rebound = LaneRun::of(&self.dispatch) != run;
        if rebound {
            self.dispatch.field_entries = field_entries();
            self.context.stack_limit = native_stack_limit();
            self.dispatch.program_id = run.program_id;
            self.dispatch.residual = run.residual;
            self.dispatch.stores_specialized = run.stores_specialized;
            storage().bind(&mut self.dispatch);
        }
        if self.context.interrupt_owner != owner {
            self.context.interrupt = interrupt.atomic_flag() as *const _;
            self.context.interrupt_owner = owner;
            self.context.adapter_payload = (&raw mut self.dispatch).cast();
        }
        rebound
    }

    pub(super) fn new() -> Self {
        let mut context = CallContext::native_adapter(std::ptr::null_mut(), std::ptr::null(), None);
        context.callout =
            method_exit_in_lane as unsafe extern "C" fn(u64, u64, u64, u64) -> i64 as usize;
        Self {
            context,
            dispatch: JsStepDispatch::idle(),
            scratch: Vec::new(),
            admits_frames: false,
        }
    }
}

thread_local! {
    pub(super) static LANE_FRAME: std::cell::UnsafeCell<Option<BodyRunContext>> = const { std::cell::UnsafeCell::new(None) };
}

/// This thread's lane frame, made at its first lane body run.
/// The lowering line of the guard the lane body that just ran left at, reset; zero where it
/// recorded none (`VmFacts::diagnostics`).
pub(crate) fn take_lane_exit_line() -> u64 {
    // SAFETY: as `lane_frame`.
    unsafe { std::mem::take(&mut (*frame_in_lane()).dispatch.exit_line) }
}
