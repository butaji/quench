//! Stable facts: what a lowering folds under code dependencies, and that changing one
//! retires the code that folded it.

use crate::compiled_ext_traits::*;
use cranelift_codegen::ir::{self, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::lane_words::{frame_word, set_frame_word};
use crate::compiled_prelude::*;
use crate::compiled_ext_traits::*;
use cranelift_codegen::entity::{SecondaryMap, packed_option::PackedOption};
use cranelift_codegen::ir::{MemFlagsData, Signature, UserFuncName};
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

use crate::compiled::*;

/// Stable facts change while compiled bodies hold them: a prototype's value, written by a
/// callee in the middle of a hot loop that read it as a constant, and a method name a cache
/// first names after a loop stored that name directly. Each mode computes the same values.
#[test]
fn stable_facts_changed_mid_run_leave_compiled_bodies_with_exact_results() {
    let source = r#"
        var C = function () {}; C.prototype.k = 1; var c = new C();
        function bump() { C.prototype.k = C.prototype.k + 1; }
        function read(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + c.k) | 0; if (i === 50) bump(); } return s; }
        var reads = 0; for (var j = 0; j < 400; j++) reads = (reads + read(100)) | 0;
        var o = { a: 0, b: 0 };
        function store(x) { for (var i = 0; i < 20; i++) { o.a = x + i; } return o.a; }
        var stores = 0; for (var j = 0; j < 400; j++) stores = (stores + store(j)) | 0;
        var named = { a() { return 7; } }; var calls = 0;
        for (var j = 0; j < 50; j++) calls += named.a();
        for (var j = 0; j < 400; j++) stores = (stores + store(j)) | 0;
        globalThis.answer = [reads, stores, calls, C.prototype.k, o.a].join(",");
    "#;
    let program = quench_runtime::Engine::specialize(source, "stable-facts-mid-run.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        let answer = vm.intern_atom("answer");
        let value = vm.own_property(vm.realm.globals, answer).unwrap();
        answers.push(vm.heap_reads().string(value).unwrap().to_string());
    }
    assert_eq!(
        answers[0], answers[1],
        "interpreted and compiled runs agree"
    );
}

/// The first Script of `global_bindings_changed_under_compiled_bodies_read_as_the_interpreter_reads`.
const GLOBAL_FACTS_FIRST: &str = r#"
        var total = 0;
        function f1(x) { return x + 1; }
        function useF(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + f1(i)) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useF(4)) | 0;
        f1 = function (x) { return x * 2; };
        for (var k = 0; k < 300; k++) total = (total + useF(4)) | 0;
        var ONCE = 5;
        function useOnce(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + ONCE) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useOnce(3)) | 0;
        ONCE = 6;
        for (var k = 0; k < 300; k++) total = (total + useOnce(3)) | 0;
        globalThis.CFG = { m: 3 };
        function useCfg(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + CFG.m) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + useCfg(3)) | 0;
        Object.defineProperty(globalThis, "CFG", { value: { m: 10 }, writable: true, configurable: true });
        for (var k = 0; k < 300; k++) total = (total + useCfg(3)) | 0;
        Object.defineProperty(globalThis, "CFG", { get() { return { m: 100 }; }, configurable: true });
        for (var k = 0; k < 300; k++) total = (total + useCfg(3)) | 0;
        var G = 1;
        function writeInside(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + G) | 0; if (i == 2) G = G + 1; } return s; }
        for (var k = 0; k < 3000; k++) total = (total + writeInside(4)) | 0;
        var H = 1;
        function bumpH() { H = H + 1; }
        function readAround(n) { var s = 0; for (var i = 0; i < n; i++) { s = (s + H) | 0; if (i == 1) bumpH(); s = (s + H) | 0; } return s; }
        for (var k = 0; k < 3000; k++) total = (total + readAround(3)) | 0;
        globalThis.T = 1;
        function readT(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + T) | 0; return s; }
        for (var k = 0; k < 3000; k++) total = (total + readT(2)) | 0;
        delete globalThis.CFG;
        try { useCfg(1); } catch (e) { total += 7; }
        globalThis.answer = String(total);
    "#;

/// Its later Scripts.
const GLOBAL_FACTS_LATER: [&str; 3] = [
    "let T = 20; var a2 = 0; for (var k = 0; k < 3000; k++) a2 = (a2 + readT(2)) | 0; answer += ',' + a2;",
    "let M = 1; function readM(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + M) | 0; return s; } \
     var a3 = 0; for (var k = 0; k < 3000; k++) a3 = (a3 + readM(2)) | 0; answer += ',' + a3;",
    "M = 5; var a4 = 0; for (var k = 0; k < 3000; k++) a4 = (a4 + readM(2)) | 0; answer += ',' + a4;",
];

/// Global bindings that hot loops read change under the compiled bodies that folded them: a
/// top-level function reassigned, a var written once and again, a property redefined as data
/// and as an accessor, written inside the loop and by a callee between two reads, deleted; a
/// later Script's lexical declaration shadowing a property, and a lexical binding assigned.
/// The values are Node's.
#[test]
fn global_bindings_changed_under_compiled_bodies_read_as_the_interpreter_reads() {
    let program =
        quench_runtime::Engine::specialize(GLOBAL_FACTS_FIRST, "global-facts.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        for (index, source) in GLOBAL_FACTS_LATER.iter().enumerate() {
            vm.eval_script_source(&program, source, &format!("global-facts-{index}.js"))
                .unwrap();
        }
        let answer = vm.intern_atom("answer");
        let value = vm.own_property(vm.realm.globals, answer).unwrap();
        assert_eq!(
            vm.heap_reads().string(value).unwrap().to_string(),
            "45243007,120000,6000,30000",
            "{mode:?}"
        );
    }
}
