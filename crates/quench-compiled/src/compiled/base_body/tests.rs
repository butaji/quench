use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::admission::{Refusal, refuse};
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
use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
use cranelift_codegen::ir::{MemFlagsData, Signature, UserFuncName};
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
    CallCode, LoopCompile, OsrCompile, OsrOnline, PendingOsrRegion, RegionCalls, RegionStart,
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
use crate::compiled::direct_call::direct_call;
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
use quench_runtime::vm::jit_backend::NativeCompileRejection;
use quench_runtime::vm::engine_types::CompiledJsFunction;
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
use crate::compiled::js_function_ext::*;
use crate::compiled::region_core::*;
use crate::compiled::guard_setup::*;
use crate::compiled::js_tier_methods::*;
use crate::compiled::tier_entry_api::*;

use crate::compiled_ext_traits::*;
use crate::test_oracle::{Expect, Run, Tier, assert_tier_agrees_after};
use quench_runtime::test_host::TestHost;
use quench_runtime::vm::tier_events::Event;
use quench_runtime::{Engine, JitMode};
#[path = "tests/field_and_property_access.rs"]
mod field_and_property_access;

#[path = "tests/inlined.rs"]
pub mod inlined;
#[path = "tests/returns.rs"]
pub mod returns;

/// What a program prints, run in the interpreter and under `--b-jit`, and the runs of lane bodies
/// the second made (all, and those that completed their activation).
pub fn run_both(source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_in(JitMode::BaseOnly, source)
}

/// `run_both` with the compiled run under `mode`.
pub fn run_in(mode: JitMode, source: &str) -> (Vec<String>, Vec<String>, [usize; 2]) {
    run_after(mode, &[], source)
}

/// `run_in` of `source` after the global scripts `scripts` (source and name) ran in the same realm: what they declare
/// is retained in the realm's records when `source` runs. The oracle has the tiers agree and engage; the printed lines
/// come twice, as the two runs share them.
pub fn run_after(
    mode: JitMode,
    scripts: &[(&str, &str)],
    source: &str,
) -> (Vec<String>, Vec<String>, [usize; 2]) {
    let tier = if mode == JitMode::UltraOnly {
        Tier::UJit
    } else {
        Tier::BJit
    };
    let run = assert_tier_agrees_after(scripts, source, tier, Expect::ENGAGED);
    let runs = [Event::Entered, Event::Returned].map(|event| run.events.count(event) as usize);
    (run.outcome.printed.clone(), run.outcome.printed, runs)
}

/// A loop function entered many times runs compiled and completes its activations there: as a
/// whole-function body, or inlined into the region of the top-level loop that calls it, which then
/// runs whole; it prints what the interpreter does.
#[test]
fn a_loop_function_runs_as_a_body() {
    let run = assert_tier_agrees_after(
        &[],
        "function f(a, b) { let s = 0; for (let i = 0; i < b; i++) s = s + a * i; return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k, 20)) | 0;
         print(t); print(f(3, 5)); print(f(0.5, 8)); print(f(2147483647, 3)); print(f('3', 4));",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let [runs, returns] = [Event::Entered, Event::Returned].map(|event| run.events.count(event));
    assert!(
        (runs > 100 && returns > 100) || ran_whole_in_a_region(&run),
        "the body ran {runs} times and completed {returns}, and no region ran whole: {:?}",
        run.events
    );
}

/// An instruction the interpreter runs in the middle of the function (a native call through the
/// helper row) continues the body, whose rows go on with the registers the call left.
#[test]
fn a_native_call_in_the_middle_continues_the_body() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function g(a, b) { let s = 0; for (let i = 0; i < b; i++) { s = s + a * i; } const m = Math.floor(s / 3); let r = m; for (let j = 0; j < 4; j++) r = r + j * a; return r + a; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + g(k, 9)) | 0;
         print(t); print(g(7, 11)); print(g(-5, 4)); print(g(1.5, 6));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}

/// A call of a script function, direct through its entry cell where its body exists and by the
/// helper row before, returns its result into the caller's register, which the caller's rows read.
#[test]
fn a_script_call_runs_in_a_body() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function sq(x) { return x * x; }
         function f(n) { let s = 0; for (let i = 0; i < n; i++) s = s + sq(i); return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 9)) | 0;
         print(t); print(f(12)); print(f(2.5));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the bodies ran {runs} times");
}

/// A callee that raises, or one that leaves inside, ends the caller's body as the interpreter's
/// run does: the same output and the same exception.
#[test]
fn a_leave_inside_a_callee_ends_the_callers_body() {
    let (interpreted, compiled, _) = run_both(
        "function pick(x) { if (x > 250) throw new Error('big ' + x); return x + 1; }
         function f(n) { let s = 0; for (let i = 0; i < n; i++) s = s + pick(i); return s; }
         let t = 0; for (let k = 0; k < 200; k++) t = (t + f(k % 9)) | 0;
         print(t);
         try { f(300); } catch (e) { print(e.message); }",
    );
    assert_eq!(interpreted, compiled);
}

/// Recursion: each activation is its own body run or interpreter run, and the results agree.
#[test]
fn recursion_prints_what_the_interpreter_prints() {
    let (interpreted, compiled, _) = run_both(
        "function fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }
         print(fib(22)); print(fib(5)); print(fib(1.5));",
    );
    assert_eq!(interpreted, compiled);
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

/// The same loop as `capture_reads_run_in_a_region` in a Script's root runs whole in the root's
/// loop region: the root's block bindings are registers, its global declarations environment
/// slots, and nothing leaves.
#[test]
fn a_script_root_loop_over_a_closure_runs_whole_in_a_region() {
    let run = assert_tier_agrees_after(
        &[],
        "function make(k) { return function (x) { return x * k + 1; }; }
         const f = make(3); let t = 0;
         for (let i = 0; i < 300; i++) t = (t + f(i)) | 0;
         print(t);",
        Tier::BJit,
        Expect::ENGAGED,
    );
    assert_eq!(run.events.count(Event::OsrLeft), 0);
    assert_eq!(run.events.count(Event::LeftAt), 0);
    assert!(run.events.count(Event::OsrEntered) >= 1);
}

/// A `while` loop whose test and back edge are rows runs in the body, as does the `ToNumeric` of
/// a postfix update's old value; one that is no Number leaves at it, and the interpreter converts.
#[test]
fn loops_and_to_numeric_run_in_a_body() {
    assert_bodies_never_leave(
        "function down(n) { let c = 0; while (n > 0) { c = c + n--; } return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + down(k % 7)) | 0;
         print(t);",
    );
    let (interpreted, compiled, _) = run_both(
        "function down(n) { let c = 0; while (n > 0) { c = c + n--; } return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + down(k % 7)) | 0;
         print(t); print(down('5')); print(down(null)); print(down(2.5));",
    );
    assert_eq!(interpreted, compiled);
}

/// Branches back that are conditional (`continue`, `do`-`while`) poll the interrupt flag and
/// print what the interpreter prints, in the callee's body or inlined into the caller's region.
#[test]
fn conditional_branches_back_print_what_the_interpreter_prints() {
    let run = assert_tier_agrees_after(
        &[],
        "function odds(n) { let i = 0, c = 0; do { i = i + 1; if (i < 3) continue; c = c + i; } while (i < n); return c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + odds(k % 11 + 1)) | 0;
         print(t); print(odds(40));",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let runs = run.events.count(Event::Entered);
    assert!(
        runs > 100 || ran_whole_in_a_region(&run),
        "the body ran {runs} times and no region ran whole: {:?}",
        run.events
    );
}

/// A parameter dead at entry gets no entry guard: it may hold anything, and the body still runs.
#[test]
fn a_dead_parameter_is_not_guarded_at_entry() {
    assert_bodies_never_leave(
        "function f(a, junk) { junk = 1; return a + junk; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k, k % 2 ? 'x' : { y: 1 })) | 0;
         print(t);",
    );
}

/// `this`, the truthiness of a value (a branch and a negation) and a number's negation run as
/// rows in the body, and print what the interpreter prints for every kind of value.
#[test]
fn this_truthiness_and_negation_print_what_the_interpreter_prints() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function f(a, b) { let c = this ? 1 : 0; if (!a) c = c + 10; if (b) c = c + 100; return c + -a + (!b ? 1000 : 0); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 5, k % 3)) | 0;
         print(t); print(f(0, 0)); print(f(2.5, '')); print(f(-0, 'x')); print(f(NaN, null)); print(f('7', 1)); print(f.call(null, 1, 2));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}

/// A field the receiver's prototype holds folds to the value the holder holds when the body is
/// compiled, under a dependency on the holder's values: a change a call inside the body makes is
/// seen by the read after the call (the body reads its invalidation word there), and a change
/// between runs retires the body.
#[test]
fn folded_prototype_reads_see_changes_a_call_in_the_body_makes() {
    let (interpreted, compiled, _) = run_both(
        "const proto = { scale: 3 }; const o = Object.create(proto); o.x = 2;
         function bump() { proto.scale = proto.scale + 1; }
         function area(p) { const a = p.x * p.scale; bump(); return a + p.x * p.scale; }
         let t = 0; for (let k = 0; k < 300; k++) { proto.scale = 3; t = (t + area(o)) | 0; }
         print(t); print(area(o)); proto.scale = 10; print(area(o));",
    );
    assert_eq!(interpreted, compiled);
}

/// A `throw` a handler of the same function covers is the catch's jump in the body: the thrown
/// value goes to the handler's register (or nowhere, for a catch with no binding) and control to
/// its block, so every activation completes in the body, with the output the interpreter's.
#[test]
fn a_throw_a_handler_covers_is_a_jump_in_the_body() {
    assert_bodies_never_leave(
        "function f(n) { let s = 0; for (let i = 0; i < n; i++) { try { if (i % 3 === 0) throw i; s = s + 1; } catch (e) { s = s + e; } } return s; }
         function g(n) { let s = 0; for (let i = 0; i < n; i++) { try { throw 1; } catch { s = s + 2; } } return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 9) + g(3)) | 0;
         print(t); print(f(20)); print(g(5));",
    );
}

/// A `throw` of a non-Error value, nested handlers and a rethrow from a handler the same function
/// covers all end in the handler the interpreter finds.
#[test]
fn nested_handlers_and_rethrows_print_what_the_interpreter_prints() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "function f(n, v) { let s = 0; for (let i = 0; i < n; i++) { try { try { throw v; } catch (e) { s = s + 1; throw i; } } catch (g) { s = s + g; } } return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 7, k % 2 ? 'a' : null)) | 0;
         print(t); print(f(4, undefined)); print(f(3, { x: 1 }));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the bodies ran {runs} times");
}

/// A `throw` no handler of its function covers ends the body at the `throw`, the exception stashed
/// for the lane to raise there: the caller's handler gets the same value and message.
#[test]
fn a_throw_no_handler_covers_ends_the_body_and_reaches_the_caller() {
    let (interpreted, compiled, _) = run_both(
        "function pick(x) { if (x > 5) throw new RangeError('big ' + x); if (x > 3) throw x; return x; }
         function f(n) { let s = 0; for (let i = 0; i < n; i++) { try { s = s + pick(i); } catch (e) { s = s + (typeof e === 'number' ? e : e.message.length); } } return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + f(k % 9)) | 0;
         print(t);
         try { pick(9); } catch (e) { print(e.name); print(e.message); }
         try { pick(4); } catch (e) { print(e); }",
    );
    assert_eq!(interpreted, compiled);
}

/// `typeof`, `instanceof` and `in` are the interpreter's operations made in place by the step
/// helper, for every kind of operand: the body completes and prints what the interpreter prints.
#[test]
fn typeof_instanceof_and_in_run_in_a_body() {
    assert_bodies_never_leave(
        "function kind(v) { return (typeof v === 'number' ? 1 : 0) + (typeof v === 'string' ? 2 : 0) + (typeof v === 'function' ? 4 : 0) + (typeof v === 'undefined' ? 8 : 0); }
         function has(o, k) { return k in o ? 1 : 0; }
         function inst(v, c) { return v instanceof c ? 1 : 0; }
         const values = [1, 'a', function () {}, undefined, null, {}, [], 2.5]; let t = 0;
         for (let k = 0; k < 300; k++) t = (t + kind(values[k % 8]) + has({ p: 1 }, k % 2 ? 'p' : 'q') + inst([], k % 2 ? Array : Object)) | 0;
         print(t); print(kind(Symbol())); print(has([1, 2], 1)); print(has([1, 2], 'length')); print(inst(function () {}, Function));",
    );
    let (interpreted, compiled, _) = run_both(
        "function has(o, k) { return k in o; }
         function inst(v, c) { return v instanceof c; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + (has({ p: 1 }, 'p') ? 1 : 0) + (inst([], Array) ? 1 : 0)) | 0;
         print(t);
         try { has(5, 'p'); } catch (e) { print(e.constructor.name); }
         try { inst({}, 5); } catch (e) { print(e.constructor.name); }
         try { inst({}, { [Symbol.hasInstance]() { throw new Error('h'); } }); } catch (e) { print(e.message); }",
    );
    assert_eq!(interpreted, compiled);
}

/// A block scope per iteration (`CloneEnv`) with closures that capture its bindings, and a
/// binding in its temporal dead zone, run in the body: each closure sees its own iteration's copy.
#[test]
fn block_scopes_with_closures_run_in_a_body() {
    assert_bodies_never_leave(
        "function scopes(n) { let first, last; for (let j = 0; j < n; j++) { let c = j * 2; const g = function () { return c + j; }; if (j === 0) first = g; else last = g; } return (first ? first() : 0) + (last ? last() : 0); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + scopes(k % 6)) | 0;
         print(t); print(scopes(4));",
    );
    let (interpreted, compiled, _) = run_both(
        "function tdz(n) { let s = 0; for (let i = 0; i < n; i++) { try { s = s + z; let z = 1; } catch (e) { s = s + 1; } } return s; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + tdz(k % 5)) | 0;
         print(t); print(tdz(3));",
    );
    assert_eq!(interpreted, compiled);
}

/// A class's construction (the constructor's own body, `crate::compiled::base_body`, heritage validation and a method
/// that reads `crate::compiled::base_body`) prints what the interpreter prints; the constructions leave their callers'
/// bodies (`Construct` of a class constructor is the interpreter's), so a caller whose every run
/// constructs never completes one and runs in the lane again (`verdict`).
#[test]
fn class_construction_and_super_print_what_the_interpreter_prints() {
    let run = assert_tier_agrees_after(
        &[],
        "class A { constructor(v) { this.v = v; } get() { return this.v; } }
         class B extends A { constructor(v) { crate::compiled::base_body(v + 1); this.w = 2; } get() { return crate::compiled::base_body.get() * this.w; } }
         function make(v) { return new B(v).get(); }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + make(k % 5)) | 0;
         print(t);
         try { class Bad extends 5 {} } catch (e) { print(e.constructor.name); }
         try { new (class C extends A { constructor() { this.x = 1; } })(); } catch (e) { print(e.constructor.name); }",
        Tier::BJit,
        Expect::ENGAGED,
    );
    let events = &run.events;
    assert!(
        events.count(Event::Entered) > 0 && events.count(Event::LeftAt) > 0,
        "no body left at a construction: {events:?}"
    );
    assert_eq!(
        events.count(Event::Returned),
        0,
        "a run completed past a construction the interpreter makes: {events:?}"
    );
}

/// A callee of the realm active when a body is compiled may be inlined; once another realm is active
/// the same function belongs to a foreign one, and the fold is refused (its rows would read the
/// active realm's globals, not its own).
#[test]
fn a_callee_of_another_realm_is_not_inlinable() {
    let program = Engine::specialize("function g(x) { return x + 1; }", "realm.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    let atom = vm.lookup_atom("g").unwrap();
    let callee = vm.own_property(vm.realm.globals, atom).unwrap();
    let Some(quench_runtime::tier_surface::FunctionRecord {
        kind: quench_runtime::tier_surface::FunctionKind::User(_, function),
        ..
    }) = vm.function_record(callee)
    else {
        panic!("a script function")
    };
    let function = *function;
    let residual = vm.programs.get(vm.active.program).unwrap();
    assert!(
        vm.same_realm_user_target(callee).is_some(),
        "the function belongs to the active realm"
    );
    let foreign = vm.create_realm_global(&program).unwrap();
    vm.switch_realm_global(foreign);
    assert!(
        vm.inlinable_callee(&residual, callee, function).is_none(),
        "a callee of another realm is not folded"
    );
}

/// A global counter read and written by name, and the `typeof` of a global, run as rows over the
/// global object's slot (held under its layout), so a body makes none of them leave.
#[test]
fn global_counter_loops_run_in_a_body_without_leaving() {
    assert_bodies_never_leave(
        "var counter = 0;
         function bump(n) { for (let i = 0; i < n; i++) { counter = (counter + i) | 0; } return counter; }
         function kind() { return typeof counter; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + bump(9)) | 0;
         print(t); print(counter); print(kind());",
    );
}

/// A global redefined as an accessor retires the code that held its slot: the writes and reads that
/// follow are the accessor's, as in the interpreter, and so is a store of another type.
#[test]
fn a_global_redefined_as_an_accessor_retires_the_bodies_that_held_it() {
    let (interpreted, compiled, [runs, _]) = run_both(
        "globalThis.total = 0; let reads = 0;
         function bump(n) { for (let i = 0; i < n; i++) { total = (total + i) | 0; } return total; }
         let t = 0; for (let k = 0; k < 300; k++) t = (t + bump(5)) | 0;
         print(t);
         Object.defineProperty(globalThis, 'total', { get() { reads++; return 3; }, set(v) { reads += 10; }, configurable: true });
         for (let k = 0; k < 20; k++) t = (t + bump(5)) | 0;
         print(t); print(reads); print(typeof total);
         total = 'text'; print(typeof total); print(bump(2));",
    );
    assert_eq!(interpreted, compiled);
    assert!(runs > 100, "the body ran {runs} times");
}
