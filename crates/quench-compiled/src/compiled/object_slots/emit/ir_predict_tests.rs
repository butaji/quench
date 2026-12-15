//! The static Ir predictor (S1.12, TOD-2153): each staged Number row's u-jit projection, compiled through
//! `Emit` as a one-row Cranelift function on the row's common operand facts, and the machine instructions
//! of its fast path counted, so the 3C+6 bound (S1.17) and the tier order can be judged for a row before
//! any benchmark op measures it. The rows file `crates/quench-tier-corpus/ir_predict.txt` is generated
//! here (`QUENCH_IR_PREDICT_WRITE=1`) and held to the code on the host ISA it names; quench-gate's
//! `ir-predict` step joins it with the C twins, and the ir-budget step's c-bound section reads it for a
//! row whose kernel this run did not measure.
//!
//! A row's operands arrive as Cranelift values of their register homes' types (an int32 an `i32`, a
//! binary64 an `f64`: `tier_homomorphism_tests::EmitNumberFrame`), its defined word is stored through a
//! result pointer, and its miss edge leaves. The fast path is the fewest instructions from the entry to the
//! return, decoded as x86-64: a path that reaches the miss edge leaves. The same function defining its first
//! operand unchanged is the harness (prologue, store, return), whose path is subtracted. A call on the
//! path counts as one instruction: the callee is not followed.

use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::object_slots::*;
use quench_emit::regions;
use quench_runtime::staged::emitted_words;
use quench_runtime::staged::flow::FlowStage;
use quench_runtime::staged::machine::{
    Binary, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Unary,
};
use quench_runtime::staged::math::FloatUnary;
use quench_runtime::staged::number_machine as numbers;
use quench_runtime::staged::region::Mutability;
use quench_runtime::staged::{Access, Domain, NumericStage, Stage, Table};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
use crate::compiled::*;
use quench_runtime::tier_surface::PlainPropertyStorage;
use quench_runtime::vm::engine_types::NativeFieldLoad;
use quench_runtime::vm::engine_types::InheritedConstant;
use crate::compiled::object_slots::emit::Emit;
use crate::compiled::lane_words::{frame_word, set_frame_word};
use crate::compiled_prelude::*;
use crate::compiled_ext_traits::*;
use quench_emit::codegen::entity::{SecondaryMap, packed_option::PackedOption};
use quench_emit::codegen::ir::{MemFlagsData, Signature, UserFuncName};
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

use crate::compiled_unit_tests::compiled_object_slots_emit_tier_homomorphism_tests::EmitNumberFrame;
use crate::compiled::object_slots::emit::*;
use quench_emit::codegen::ir::AbiParam;
use quench_emit::codegen::ir::InstBuilder;
use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction};
use quench_runtime::bytecode::Register;
use quench_runtime::staged::numeric::{
    ArithmeticOperation, BitwiseNotOperation, BitwiseOperation, ExtremeOperation, ImulOperation,
    IncDecOperation, IntCaseOperation, MathOperation, RelationOperation, RelationValueOperation,
    RemainderOperation, ToNumericOperation, UnaryOperation,
};
use quench_runtime::staged::{self as staged, NegativeZero, NumberOperation, Overflow};
use quench_runtime::vm::operations::{
    NumberUnary,
};
use std::collections::{BTreeSet, VecDeque};

#[path = "ir_predict_tests/cases.rs"]
mod cases;
#[path = "ir_predict_tests/harness.rs"]
mod harness;
use cases::{binary_cases, unary_cases};
use harness::predicted;

/// The generated predictions, from this crate's manifest directory.
const PREDICTIONS: &str = "../quench-tier-corpus/ir_predict.txt";
/// Every staged row and its C twin (S1.17): each `NumberOperation::` row must have a prediction.
const ROWS: &str = "../quench-tier-corpus/c_twin_rows.txt";
/// `1` rewrites `PREDICTIONS` from the code instead of holding it.
const WRITE: &str = "QUENCH_IR_PREDICT_WRITE";
/// The rows' prefix in the rows file.
const ROW_PREFIX: &str = "NumberOperation::";
/// The header line naming the ISA the counts were taken on.
const ISA_PREFIX: &str = "# isa: ";
const HEADER: &str = "# Static u-jit instruction prediction per staged Number row (S1.12, TOD-2153): `row insns facts`, insns the\n\
# machine instructions of the row's fast path (no leave) on its common operand facts, the harness subtracted, or\n\
# `row - reason`. Generated from the code: QUENCH_IR_PREDICT_WRITE=1 cargo test -p quench-runtime-engine --lib\n\
# ir_predict. Read by quench-gate (step ir-predict; ir-budget section c-bound). Never edit by hand.\n";
/// The register a row defines; its operands are registers 0 and 1.
const DESTINATION: Register = Register::from_raw(2);

/// The predictions file's text on `isa`.
fn render(isa: &dyn quench_emit::codegen::isa::TargetIsa) -> String {
    let flags: Vec<&str> = isa
        .isa_flags()
        .iter()
        .filter(|flag| flag.as_bool() == Some(true))
        .map(|flag| flag.name)
        .collect();
    let mut text = format!("{HEADER}{ISA_PREFIX}{} {}\n", isa.triple(), flags.join(","));
    for case in binary_cases().iter().chain(&unary_cases()) {
        let row = case.row;
        match predicted(isa, case) {
            Ok(count) => text.push_str(&format!("{row} {count} {}\n", case.facts)),
            Err(reason) => text.push_str(&format!("{row} - {reason}\n")),
        }
    }
    text
}

/// The rows a file names, `#` lines its header.
fn named_rows(text: &str) -> BTreeSet<&str> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split(' ').next())
        .filter(|row| row.starts_with(ROW_PREFIX))
        .collect()
}

/// Every Number row of the rows file is predicted, and the held file is the code's on the ISA it names (a
/// host of other CPU features prints the difference and keeps the file: the counts are that ISA's).
#[test]
fn ir_predict_number_rows_are_predicted_from_their_emit_projection() {
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    let text = render(&*isa);
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let rows = std::fs::read_to_string(directory.join(ROWS)).unwrap();
    assert_eq!(
        named_rows(&text),
        named_rows(&rows),
        "every {ROW_PREFIX} row of {ROWS} has a case here, and no other"
    );
    eprintln!("{text}");
    let path = directory.join(PREDICTIONS);
    if std::env::var(WRITE).as_deref() == Ok("1") {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let held = std::fs::read_to_string(&path).unwrap_or_default();
    let isa_line = |text: &str| {
        text.lines()
            .find(|line| line.starts_with(ISA_PREFIX))
            .map(str::to_owned)
    };
    if isa_line(&held) != isa_line(&text) {
        eprintln!(
            "ir_predict: {PREDICTIONS} holds counts of {:?}, this host is {:?}: not compared",
            isa_line(&held),
            isa_line(&text)
        );
        return;
    }
    assert_eq!(held, text, "{PREDICTIONS} is stale: rerun with {WRITE}=1");
}
