//! The element rows over a loop's hoisted array, read in the IR the lane lowers them to.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use cranelift_codegen::{
    dominator_tree::DominatorTree, flowgraph::ControlFlowGraph, loop_analysis::LoopAnalysis,
};
use quench_runtime::bytecode::Class;
#[path = "element_tests/comparisons_and_bounds.rs"]
mod comparisons_and_bounds;
#[path = "element_tests/conversions_and_widths.rs"]
mod conversions_and_widths;
#[path = "element_tests/holes_and_hoists.rs"]
mod holes_and_hoists;

pub(crate) const SUM: &str =
    "function sum(a, n) { var s = 0; for (var i = 0; i < n; i++) { s += a[i]; } return s; }";
const FILL: &str = "function fill(a, n) { for (var i = 0; i < n; i++) { a[i] = i; } }";

/// The loop region of the function `source` declares, over dense views; `observed` types its element
/// reads Numbers (`ObservedRead`), `left` records that its element stores left before (`generic`).
fn region(source: &str, observed: bool, left: bool) -> ir::Function {
    region_over(source, observed, left, ElementViews::Dense)
}

/// `region` over the element `views`.
fn region_over(source: &str, observed: bool, left: bool, views: ElementViews) -> ir::Function {
    let program = quench_runtime::Engine::specialize(source, "element-rows.js").unwrap();
    let (unit, header) = element_loop_unit(&program);
    let (reads, generic) = element_accesses(&unit, observed, left);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let addresses = LaneHelper::addresses();
    lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(addresses),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &generic,
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &reads,
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::PrefixFrom(header),
        Completion::Body,
        views,
        true,
    )
    .expect("a loop region")
    .function
}

/// The lane unit of the second function of `program` and the header of its first back edge.
fn element_loop_unit(program: &ResidualProgram) -> (super::super::lane_unit::Unit, usize) {
    let unit = super::super::lane_unit::unit(
        &program,
        1,
        program.function(1),
        &|_, _| Vec::new(),
        &|_| None,
    )
    .unwrap();
    let header = quench_runtime::bytecode::back_edges_of(unit.instructions.iter().copied())
        .map(|(_, header)| header)
        .min()
        .unwrap();
    (unit, header)
}

/// The observed reads and the generic stores of `unit`'s element accesses.
fn element_accesses(
    unit: &super::super::lane_unit::Unit,
    observed: bool,
    left: bool,
) -> (Vec<super::super::facts::ObservedRead>, Vec<usize>) {
    let at = |class: Class| -> Vec<usize> {
        unit.instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| instruction.op().class() == class)
            .map(|(pc, _)| pc)
            .collect()
    };
    let reads: Vec<_> = at(Class::GetIndex)
        .into_iter()
        .filter(|_| observed)
        .map(|pc| super::super::facts::ObservedRead {
            pc,
            ty: Type::NUMBER,
            kind: None,
        })
        .collect();
    let generic = if left {
        at(Class::SetIndex)
    } else {
        Vec::new()
    };
    (reads, generic)
}

/// The instructions of `function`'s loop blocks.
fn loop_body(function: &ir::Function) -> Vec<ir::Inst> {
    let cfg = ControlFlowGraph::with_function(function);
    let dom = DominatorTree::with_function(function, &cfg);
    let mut loops = LoopAnalysis::new();
    loops.compute(function, &cfg, &dom);
    function
        .layout
        .blocks()
        .filter(|&block| loops.innermost_loop(block).is_some())
        .flat_map(|block| function.layout.block_insts(block))
        .collect()
}

/// Whether `value` is the integer constant `bits`.
fn is_constant(function: &ir::Function, value: ir::Value, bits: u64) -> bool {
    let ir::ValueDef::Result(def, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    matches!(function.dfg.insts[def], ir::InstructionData::UnaryImm { opcode: ir::Opcode::Iconst, imm } if imm.bits() as u64 == bits)
}

/// The comparisons in `body` against the hole (`Value::DELETED`).
fn hole_tests(function: &ir::Function, body: &[ir::Inst]) -> usize {
    body.iter()
        .filter(|&&inst| match function.dfg.insts[inst] {
            ir::InstructionData::IntCompare { args, .. } => args
                .iter()
                .any(|&arg| is_constant(function, arg, Value::DELETED.to_bits())),
            _ => false,
        })
        .count()
}

/// The calls to the element store's host helper in `body`.
fn index_set_calls(function: &ir::Function, body: &[ir::Inst]) -> usize {
    let helper = LaneHelper::addresses()[LaneHelper::IndexSet as usize] as usize;
    body.iter()
        .filter(|&&inst| {
            function.dfg.insts[inst].opcode() == ir::Opcode::CallIndirect
                && is_constant(function, function.dfg.inst_args(inst)[0], helper as u64)
        })
        .count()
}

/// Whether `body` loads a record table base as a read-only, movable word.
fn hoistable_loads(function: &ir::Function, body: &[ir::Inst]) -> usize {
    body.iter()
        .filter(|&&inst| {
            matches!(function.dfg.insts[inst], ir::InstructionData::Load { .. })
                && function.dfg.insts[inst]
                    .memflags_data(&function.dfg)
                    .is_some_and(|flags| flags.readonly() && flags.can_move())
        })
        .count()
}

/// The comparisons in `body` with the constant `bits`, by `icmp` or `icmp_imm`.
fn compares_with(function: &ir::Function, body: &[ir::Inst], bits: u64) -> usize {
    body.iter()
        .filter(|&&inst| match function.dfg.insts[inst] {
            ir::InstructionData::IntCompare { args, .. } => {
                args.iter().any(|&arg| is_constant(function, arg, bits))
            }
            _ => false,
        })
        .count()
}

/// The conversions between a Number and an integer in `body`.
fn conversions(function: &ir::Function, body: &[ir::Inst]) -> usize {
    body.iter()
        .filter(|&&inst| {
            matches!(
                function.dfg.insts[inst].opcode(),
                ir::Opcode::FcvtFromSint
                    | ir::Opcode::FcvtToSint
                    | ir::Opcode::FcvtToSintSat
                    | ir::Opcode::FcvtFromUint
                    | ir::Opcode::FcvtToUint
                    | ir::Opcode::FcvtToUintSat
            )
        })
        .count()
}

const MATMUL: &str = "function mm(a, b, c, n) { for (var i = 0; i < n; i++) for (var j = 0; j < n; j++) { var s = 0; \
    for (var k = 0; k < n; k++) s += a[i * n + k] * b[k * n + j]; c[i * n + j] = s; } }";

/// The innermost loop of the function `source` declares entered natively at its header as an OSR region
/// is, over typed `views`, every register an int32 of the range `entering` there (`int_entries`).
fn entered_region(source: &str, views: ElementViews, entering: IntRange) -> ir::Function {
    let program = quench_runtime::Engine::specialize(source, "index-math.js").unwrap();
    let unit = super::super::lane_unit::unit(
        &program,
        1,
        program.function(1),
        &|_, _| Vec::new(),
        &|_| None,
    )
    .unwrap();
    let (header, backedge) = first_loop_edge(&unit);
    let entries = entry_intervals(&unit, entering);
    lower_entered_loop(&program, &unit, header, backedge, &entries, views)
}

/// The header and back edge of the first loop of `unit`.
fn first_loop_edge(unit: &super::super::lane_unit::Unit) -> (usize, usize) {
    let (header, backedge) = unit
        .instructions
        .iter()
        .enumerate()
        .find_map(|(pc, instruction)| {
            successors(pc, *instruction)
                .into_iter()
                .find(|target| *target <= pc)
                .map(|target| (target, pc))
        })
        .expect("the function has a loop");
    (header, backedge)
}

/// Each register of `unit` enters with the interval `entering`.
fn entry_intervals(
    unit: &super::super::lane_unit::Unit,
    entering: IntRange,
) -> Vec<(Register, IntRange)> {
    let entries: Vec<(Register, IntRange)> = (0..unit.registers)
        .map(|register| (register, entering))
        .collect();
    entries
}

/// The loop region of `unit`, entered with `entries` and lowered over its loop edge.
fn lower_entered_loop(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    header: usize,
    backedge: usize,
    entries: &Vec<(Register, IntRange)>,
    views: ElementViews,
) -> ir::Function {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let addresses = LaneHelper::addresses();
    lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(addresses),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (entries, &[], &[]),
        &[],
        &[],
        Coverage::Loop {
            header,
            backedge,
            poll: false,
        },
        Completion::Body,
        views,
        true,
    )
    .expect("a loop region")
    .function
}

/// Whether `value` is the sign extension of an int32.
fn is_sign_extension(function: &ir::Function, value: ir::Value) -> bool {
    let ir::ValueDef::Result(def, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    function.dfg.insts[def].opcode() == ir::Opcode::Sextend
}

/// Whether `value` is an integer constant (an element's byte scale is one, a program's product has none).
fn is_any_constant(function: &ir::Function, value: ir::Value) -> bool {
    let ir::ValueDef::Result(def, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    matches!(
        function.dfg.insts[def],
        ir::InstructionData::UnaryImm { .. }
    )
}

/// The instructions of `body` of `opcode` with 64-bit operands of which `accepts` takes the operands' definitions.
fn wide_operations(
    function: &ir::Function,
    body: &[ir::Inst],
    opcode: ir::Opcode,
    accepts: impl Fn(&ir::Function, [ir::Value; 2]) -> bool,
) -> usize {
    body.iter()
        .filter(|&&inst| {
            function.dfg.insts[inst].opcode() == opcode
                && function.dfg.value_type(function.dfg.first_result(inst)) == types::I64
                && accepts(
                    function,
                    [
                        function.dfg.inst_args(inst)[0],
                        function.dfg.inst_args(inst)[1],
                    ],
                )
        })
        .count()
}

/// The branches in `body` on an int32 overflow flag: the exits an int32 operation takes.
fn overflow_exits(function: &ir::Function, body: &[ir::Inst]) -> usize {
    body.iter()
        .filter(|&&inst| {
            let ir::InstructionData::Brif { arg, .. } = function.dfg.insts[inst] else {
                return false;
            };
            matches!(function.dfg.value_def(function.dfg.resolve_aliases(arg)),
            ir::ValueDef::Result(def, 1) if matches!(function.dfg.insts[def].opcode(),
                ir::Opcode::SaddOverflow | ir::Opcode::SsubOverflow | ir::Opcode::SmulOverflow))
        })
        .count()
}

/// The unsigned `index < length` tests of element accesses among `instructions`.
fn bounds_compares(function: &ir::Function, instructions: &[ir::Inst]) -> usize {
    instructions
        .iter()
        .filter(|&&inst| {
            matches!(
                function.dfg.insts[inst],
                ir::InstructionData::IntCompare {
                    cond: IntCC::UnsignedLessThan,
                    ..
                }
            )
        })
        .count()
}

/// The signed `bound <= length` compares among `instructions`: the comparison of a loop's bound with
/// its array's length (`loop_versions`).
fn version_compares(function: &ir::Function, instructions: &[ir::Inst]) -> usize {
    instructions
        .iter()
        .filter(|&&inst| {
            matches!(
                function.dfg.insts[inst],
                ir::InstructionData::IntCompare {
                    cond: IntCC::SignedLessThanOrEqual,
                    ..
                }
            )
        })
        .count()
}

fn generic_headers(left_header: bool, header: usize) -> Vec<usize> {
    if left_header {
        vec![header]
    } else {
        Vec::new()
    }
}

/// The region of the innermost loop of `source` over `views`, with the feedback a previous body left:
/// `left_header` records that the loop's header is one a previous body left at (`generic`), and
/// `entry_bounds` is false once its entries were declined (`LoopTier::missed_entry`): either way the
/// loop's entry proves no index.
fn region_with_feedback(
    source: &str,
    views: ElementViews,
    left_header: bool,
    entry_bounds: bool,
) -> ir::Function {
    let program = quench_runtime::Engine::specialize(source, "element-rows.js").unwrap();
    let (unit, header) = element_loop_unit(&program);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let addresses = LaneHelper::addresses();
    let generic = generic_headers(left_header, header);
    lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(addresses),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &generic,
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::PrefixFrom(header),
        Completion::Body,
        views,
        entry_bounds,
    )
    .expect("a loop region")
    .function
}

/// The comparison of the entering edge: instructions of `function` outside its loops.
fn before_loops(function: &ir::Function) -> Vec<ir::Inst> {
    let body = loop_body(function);
    function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
        .filter(|inst| !body.contains(inst))
        .collect()
}
