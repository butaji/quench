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
use cranelift_codegen::ir::{self, types};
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
use quench_emit::jit_backend::NativeCompileRejection;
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

use crate::compiled_unit_tests::compiled_object_slots_emit_tier_homomorphism_tests::EmitNumberFrame;
use crate::compiled::object_slots::emit::*;
use cranelift_codegen::ir::AbiParam;
use cranelift_codegen::ir::InstBuilder;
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

/// One row as predicted: its operation on its common facts, and the facts' operand representations.
struct Case {
    /// The row as the rows file names it (`NumberOperation::` and the variant; the test holds it to the file).
    row: &'static str,
    operation: NumberOperation,
    kinds: [Domain; 2],
    facts: &'static str,
}

/// The two-operand rows on their common facts (the facts of the row's C twin, `c_twin_rows.txt`).
fn binary_cases() -> Vec<Case> {
    let (left, right, destination) = (Operand::register(Register::from_raw(0)), Operand::register(Register::from_raw(1)), DESTINATION);
    let mut cases = binary_arithmetic_cases(left, right, destination);
    cases.extend(binary_value_cases(left, right, destination));
    cases.extend(binary_numeric_cases(left, right, destination));
    cases
}

/// The addition and the relations of the two-operand rows.
fn binary_arithmetic_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::Int32;
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "Add int32, overflow and -0 leave",
            row: "NumberOperation::Arithmetic",
            operation: NumberOperation::Arithmetic(ArithmeticOperation {
                destination,
                left,
                right,
                operation: NumberArithmetic::Add,
                domain: Int32,
                overflow: Overflow::Exit,
                zero: NegativeZero::Exit,
                mode: quench_runtime::staged::ArithmeticMode::Canonical,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "LessThan int32",
            row: "NumberOperation::Relation",
            operation: NumberOperation::Relation(RelationOperation {
                left,
                right,
                relation: NumberRelation::LessThan,
                domain: Int32,
            }),
        },
    ]
}

/// The Boolean-valued relation and the bitwise rows of the two-operand rows.
fn binary_value_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        Case {
            kinds: [Float64; 2],
            facts: "LessThan binary64, Boolean value",
            row: "NumberOperation::RelationValue",
            operation: NumberOperation::RelationValue(RelationValueOperation {
                destination,
                left,
                right,
                relation: NumberRelation::LessThan,
                domain: Float64,
                strict: false,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "And int32",
            row: "NumberOperation::Bitwise",
            operation: NumberOperation::Bitwise(BitwiseOperation {
                destination,
                left,
                right,
                operation: NumberBitwise::And,
                mode: quench_runtime::staged::numeric::ArithmeticMode::Canonical,
            }),
        },
    ]
}

/// The remainder, extreme and multiply rows of the two-operand rows.
fn remainder_case(left: Operand, right: Operand, destination: Register) -> Case {
    Case {
        kinds: [Domain::Int32; 2],
        facts: "int32, divisor unproven, -0 leaves",
        row: "NumberOperation::Remainder",
        operation: NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Int32,
            zero: NegativeZero::Exit,
            divisor_nonzero: false,
            mode: quench_runtime::staged::ArithmeticMode::Canonical,
        }),
    }
}

fn binary_numeric_cases(left: Operand, right: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        remainder_case(left, right, destination),
        Case {
            kinds: [Float64; 2],
            facts: "max binary64",
            row: "NumberOperation::Extreme",
            operation: NumberOperation::Extreme(ExtremeOperation {
                destination,
                left,
                right,
                maximum: true,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::Imul",
            operation: NumberOperation::Imul(ImulOperation {
                destination,
                left,
                right,
            }),
        },
    ]
}

/// The one-operand rows on their common facts.
fn unary_cases() -> Vec<Case> {
    let (source, destination) = (Operand::register(Register::from_raw(0)), DESTINATION);
    let mut cases = unary_integer_cases(source, destination);
    cases.extend(unary_numeric_cases(source, destination));
    cases
}

/// The integer one-operand rows (increment, negate, bitwise not, numeric conversion).
fn unary_integer_cases(source: Operand, destination: Register) -> Vec<Case> {
    use Domain::Int32;
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "increment int32, overflow leaves",
            row: "NumberOperation::IncDec",
            operation: NumberOperation::IncDec(IncDecOperation {
                destination,
                source: 0,
                decrement: false,
                overflow: Overflow::Exit,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "Negate int32",
            row: "NumberOperation::Unary",
            operation: NumberOperation::Unary(UnaryOperation {
                destination,
                source,
                operation: NumberUnary::Negate,
                domain: Int32,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::BitwiseNot",
            operation: NumberOperation::BitwiseNot(BitwiseNotOperation {
                destination,
                source,
            }),
        },
    ]
}

/// The conversion, square root and table rows of the one-operand rows.
fn unary_numeric_cases(source: Operand, destination: Register) -> Vec<Case> {
    use Domain::{Float64, Int32};
    vec![
        Case {
            kinds: [Int32; 2],
            facts: "int32",
            row: "NumberOperation::ToNumeric",
            operation: NumberOperation::ToNumeric(ToNumericOperation {
                destination,
                source: 0,
            }),
        },
        Case {
            kinds: [Float64; 2],
            facts: "Sqrt binary64",
            row: "NumberOperation::Math",
            operation: NumberOperation::Math(MathOperation {
                destination,
                source,
                operation: staged::math::FloatUnary::Sqrt,
            }),
        },
        Case {
            kinds: [Int32; 2],
            facts: "int32, labels 0..=7",
            row: "NumberOperation::IntCase",
            operation: NumberOperation::IntCase(IntCaseOperation {
                destination,
                source,
                minimum: 0,
                maximum: 7,
                count: 8,
            }),
        },
    ]
}

/// The signature of a harness over operands of `kinds` and a result pointer.
fn harness_signature(isa: &dyn cranelift_codegen::isa::TargetIsa, kinds: [Domain; 2]) -> Signature {
    let home = |kind: Domain| {
        if kind == Domain::Int32 {
            types::I32
        } else {
            types::F64
        }
    };
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([
        AbiParam::new(home(kinds[0])),
        AbiParam::new(home(kinds[1])),
        AbiParam::new(types::I64),
    ]);
    signature
}

/// The word a row defined, or why it defined none on its facts.
fn defined(
    stage: &mut Emit<'_, '_>,
    frame: &mut EmitNumberFrame,
    operation: NumberOperation,
) -> Result<ir::Value, String> {
    match staged::step_of::<staged::op_kind::kind_types::Number_, _, _>(
        stage,
        frame,
        staged::Operation::Number(operation),
    ) {
        staged::Step::Value(predicate)
            if matches!(
                operation,
                NumberOperation::Relation(RelationOperation { .. })
            ) =>
        {
            Ok(predicate)
        }
        staged::Step::Value(_) => frame.values[usize::from(DESTINATION)]
            .map(|(word, _)| word)
            .ok_or_else(|| "defines no destination".to_owned()),
        staged::Step::Unresolved => Err("unresolved on its facts".to_owned()),
        staged::Step::Control(_) => Err("transfers control".to_owned()),
    }
}

/// The code of `operation` (`None`: the harness, defining its first operand) on operands of `kinds`.
fn compiled(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    operation: Option<NumberOperation>,
    kinds: [Domain; 2],
) -> Result<Vec<u8>, String> {
    let mut native =
        ir::Function::with_name_signature(UserFuncName::user(0, 0), harness_signature(isa, kinds));
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [left, right, result] = builder.block_params(entry).try_into().unwrap();
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let mut frame = EmitNumberFrame {
        values: [Some((left, kinds[0])), Some((right, kinds[1])), None],
        miss,
    };
    let word = operation.map_or(Ok(left), |op| defined(&mut stage, &mut frame, op))?;
    // The result pointer receives the word as 64 bits, as the production result store writes it.
    let widen = builder.func().dfg.value_type(word) == types::I32;
    emitted_words::store_result(&mut builder, MemFlagsData::trusted(), result, word, widen);
    emitted_words::leave(&mut builder, &[]);
    builder.switch_to_block(miss);
    emitted_words::leave(&mut builder, &[]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    quench_emit::jit_backend::compile_function(native, isa, None, |compiled, _| {
        Ok(compiled.code_buffer().to_vec())
    })
    .map_err(|rejection| format!("{rejection:?}"))
}

/// The fewest instructions from the entry of `code` to a return, a trap ending a leaving path; `None`
/// where no return is reached, or an indirect branch's targets are unknown.
fn fast_path(code: &[u8]) -> Option<usize> {
    let instructions: Vec<Instruction> = Decoder::with_ip(u64::BITS, code, 0, DecoderOptions::NONE)
        .into_iter()
        .collect();
    let mut executed = vec![0_usize; instructions.len()];
    executed[0] = 1;
    let mut queue = VecDeque::from([0]);
    while let Some(index) = queue.pop_front() {
        let instruction = &instructions[index];
        let target = || {
            instructions
                .binary_search_by_key(&instruction.near_branch_target(), Instruction::ip)
                .ok()
        };
        let successors = match instruction.flow_control() {
            FlowControl::Return => return Some(executed[index]),
            FlowControl::Next | FlowControl::Call | FlowControl::IndirectCall => {
                [Some(index + 1), None]
            }
            FlowControl::UnconditionalBranch => [target(), None],
            FlowControl::ConditionalBranch => [Some(index + 1), target()],
            FlowControl::Exception | FlowControl::Interrupt => [None, None],
            FlowControl::IndirectBranch | FlowControl::XbeginXabortXend => return None,
        };
        for next in successors
            .into_iter()
            .flatten()
            .filter(|&next| next < instructions.len())
        {
            if executed[next] == 0 {
                executed[next] = executed[index] + 1;
                queue.push_back(next);
            }
        }
    }
    None
}

/// The predicted fast-path instructions of `case`, the harness on the same operands subtracted.
fn predicted(isa: &dyn cranelift_codegen::isa::TargetIsa, case: &Case) -> Result<usize, String> {
    let path = |operation| {
        fast_path(&compiled(isa, operation, case.kinds)?)
            .ok_or_else(|| "no decodable path to its return".to_owned())
    };
    Ok(path(Some(case.operation))?.saturating_sub(path(None)?))
}

/// The predictions file's text on `isa`.
fn render(isa: &dyn cranelift_codegen::isa::TargetIsa) -> String {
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
